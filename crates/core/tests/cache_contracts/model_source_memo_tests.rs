//! The production representative cache against an uncached reference row.
//! Both feed the same named-model and country-reward/stat formulas.
use aoww_core::aircraft_service_runtime::{ModelIssue, ServiceRole, ServiceStats};
use aoww_core::sim::{AirMission, AirWingType, CountryId, EquipmentType, WarMode, World, naval_air_rules};
use aoww_core::testkit::scenarios::{air_accidents, prepare_air_flights_day};
use aoww_sim_economy::equipment_designs;
use aoww_sim_naval_air::air_operations::air_mission_assessment;
use aoww_sim_naval_air::air_wing_names::reconcile_air_wing_names;
use aoww_sim_naval_air::aircraft_service::{
    DESIGN_EVALUATIONS, ModelSource, REPRESENTATIVE_CACHE, RepresentativeCache, RepresentativeDesign, RepresentativeRow,
    RepresentativeRows, SERVICE_SOURCE_ROLES, SOURCE_EVALUATIONS, build_service_source_with, cached_representative_design,
    cached_representative_model, representative_design, service_source, source_representative,
};
use aoww_sim_naval_air::carrier_aircraft::land_carrier_air_wing;
use std::collections::BTreeMap;
use std::sync::Arc;

fn stats_bits(s: ServiceStats) -> [u32; 4] {
    [s.attack.to_bits(), s.defence.to_bits(), s.agility.to_bits(), s.speed.to_bits()]
}
fn assert_issue_bits(a: &ModelIssue, b: &ModelIssue) {
    match (a, b) {
        (ModelIssue::BadStat { stat: sa, value: va }, ModelIssue::BadStat { stat: sb, value: vb }) => {
            assert_eq!(sa, sb);
            assert_eq!(va.to_bits(), vb.to_bits());
        }
        _ => assert_eq!(a, b),
    }
}
fn assert_source_bits(a: &ModelSource, b: &ModelSource) {
    assert_eq!(a.models.keys().collect::<Vec<_>>(), b.models.keys().collect::<Vec<_>>());
    for (id, left) in &a.models {
        match (left, &b.models[id]) {
            (Ok(x), Ok(y)) => {
                assert_eq!((x.role, x.creator, x.attack_stated), (y.role, y.creator, y.attack_stated));
                assert_eq!(stats_bits(x.stats), stats_bits(y.stats));
            }
            (Err(x), Err(y)) => assert_issue_bits(x, y),
            _ => panic!("model {id}: success/error changed"),
        }
    }
    assert_eq!(a.totals, b.totals);
    assert_eq!(a.anonymous.len(), b.anonymous.len());
    for (x, y) in a.anonymous.iter().zip(&b.anonymous) {
        for (&x, &y) in x.iter().zip(y) {
            assert_eq!(stats_bits(x), stats_bits(y));
        }
    }
}
fn check_sortie_source(w: &World, reference: &ModelSource) {
    use aoww_air_service::ServiceModelSource;
    let lazy = aoww_sim_naval_air::aircraft_service::SortieSource::new(w, naval_air_rules());
    for (&id, model) in &reference.models {
        match (model, lazy.resolve_model(id)) {
            (Ok(x), Ok(Some(y))) => {
                assert_eq!((x.role, x.creator, x.attack_stated), (y.role, y.creator, y.attack_stated));
                assert_eq!(stats_bits(x.stats), stats_bits(y.stats));
            }
            (Err(x), Err(y)) => assert_issue_bits(x, &y),
            _ => panic!("sortie source changed model {id}"),
        }
    }
    for c in (0..u16::try_from(w.st.n_countries).unwrap()).rev().chain([u16::MAX]) {
        for role in [ServiceRole::Fighter, ServiceRole::Bomber, ServiceRole::Scout, ServiceRole::Cas, ServiceRole::Transport] {
            assert_eq!(lazy.role_total(c, role), reference.role_total(c, role));
            assert_eq!(lazy.anonymous_stats(c, role).map(stats_bits), reference.anonymous_stats(c, role).map(stats_bits));
        }
    }
}

#[test]
fn sortie_source_defers_inactive_countries_and_reuses_the_owner_row() {
    use aoww_air_service::ServiceModelSource;
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    let script = aoww_core::pdx::Script::from_block(&aoww_core::pdx::parse("add_political_power = 1").0, &Default::default());
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    w.research.researched[0] = vec![false, true];
    w.research.researched[1] = vec![true, false];
    reset_cache();
    let inventory = aoww_sim_naval_air::aircraft_service::ledger_source(&w, naval_air_rules());
    assert_eq!(take_evaluations(), 0);
    assert!(inventory.anonymous.is_empty());
    let source = aoww_sim_naval_air::aircraft_service::SortieSource::new(&w, naval_air_rules());
    assert_eq!(inventory.role_total(0, ServiceRole::Fighter), source.role_total(0, ServiceRole::Fighter));
    assert!(source.role_total(0, ServiceRole::Fighter).is_some());
    assert_eq!(take_evaluations(), 0);
    assert!(source.anonymous_stats(1, ServiceRole::Fighter).is_some());
    assert_eq!(take_evaluations(), SERVICE_SOURCE_ROLES.len());
    assert!(source.anonymous_stats(1, ServiceRole::Bomber).is_some());
    assert_eq!(take_evaluations(), 0);
    assert_eq!(cache_rows(), 1);
}

/// The uncached reference: every row is evaluated afresh.
struct Uncached;
impl RepresentativeRows for Uncached {
    fn with_row<R>(
        &mut self,
        w: &World,
        _: &dyn aoww_sim_naval_air::NavalAirHost,
        _: usize,
        research: &[bool],
        f: impl FnOnce(&RepresentativeRow) -> R,
    ) -> R {
        f(&SERVICE_SOURCE_ROLES.map(|r| source_representative(w, naval_air_rules(), research, r)))
    }
}
fn take_evaluations() -> usize {
    SOURCE_EVALUATIONS.with(|n| n.replace(0))
}
/// Start from an empty thread cache so evaluation counts depend only on this test.
fn reset_cache() {
    REPRESENTATIVE_CACHE.with(|c| *c.borrow_mut() = RepresentativeCache::default());
    take_evaluations();
}
fn cache_rows() -> usize {
    REPRESENTATIVE_CACHE.with(|c| c.borrow().len())
}
/// Builds the production source, checks it against the uncached reference and
/// returns how many representative evaluations the production cache needed.
fn check_source(w: &World) -> usize {
    take_evaluations();
    let cached = service_source(w, naval_air_rules());
    let evaluations = take_evaluations();
    let reference = build_service_source_with(w, naval_air_rules(), &mut Uncached);
    assert_eq!(take_evaluations(), w.st.n_countries * SERVICE_SOURCE_ROLES.len(), "reference evaluates every row");
    assert_source_bits(&cached, &reference);
    check_sortie_source(w, &reference);
    evaluations
}

#[test]
fn aircraft_source_memo_full_flags_none_errors_duplicate_ids_and_fresh_invocation() {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    assert_eq!(w.st.n_countries, 2);
    for row in &mut w.research.researched {
        *row = vec![false, true];
    }
    for row in &mut w.equipment.equipment_designs {
        row.clear();
    }
    let design = |id, kind| {
        let mut d = equipment_designs::EquipmentDesign { id, kind, ..Default::default() };
        d.plan.stats = BTreeMap::from([
            ("air_attack".into(), -0.0),
            ("air_defence".into(), 10.0),
            ("air_agility".into(), 20.0),
            ("maximum_speed".into(), 300.0),
        ]);
        d
    };
    // These malformed records are deliberately a query-only adapter witness,
    // never passed off as a loadable World. Valid save coverage is below.
    let mut missing = design(42, Some(EquipmentType::Fighter));
    missing.plan.stats.remove("air_defence");
    w.equipment.equipment_designs[0].push(missing.clone());
    missing.id = 43;
    w.equipment.equipment_designs[0].push(missing);
    let mut bad = design(44, Some(EquipmentType::Fighter));
    bad.plan.stats.insert("air_agility".into(), f64::from_bits(0x7ff8_0000_0000_0017));
    w.equipment.equipment_designs[0].push(bad);
    w.equipment.equipment_designs[0].push(design(45, None));
    w.equipment.equipment_designs[1].push(design(42, Some(EquipmentType::Cas)));
    w.pools.fighters[0] = 17;
    w.pools.transports[1] = 13;
    reset_cache();
    let source = service_source(&w, naval_air_rules());
    assert_eq!(take_evaluations(), 5, "both countries share one research row, None results included");
    assert_eq!(source.models[&42].as_ref().unwrap().creator, 1);
    assert_eq!(source.models[&42].as_ref().unwrap().role, ServiceRole::Cas);
    assert_eq!(source.models[&42].as_ref().unwrap().stats.attack.to_bits(), (-0.0f32).to_bits());
    assert!(matches!(source.models[&43], Err(ModelIssue::MissingStat("air_defence"))));
    assert!(matches!(source.models[&44], Err(ModelIssue::BadStat { stat: "air_agility", .. })));
    assert!(!source.models.contains_key(&45));
    assert!(source.anonymous.iter().flatten().all(|&s| stats_bits(s) == [1.0f32.to_bits(); 4]));
    assert_eq!(check_source(&w), 0, "the row is reused, None results included");
    // Trailing false is still part of the exact key, despite identical resolution.
    w.research.researched[1].push(false);
    assert_eq!(check_source(&w), 5);
    w.research.researched[1] = w.research.researched[0].clone();
    assert_eq!(check_source(&w), 0);
    w.research.researched[1][0] = true;
    assert_eq!(check_source(&w), 5);
    assert_eq!(cache_rows(), 3);
    // A new source sees same-day totals/design mutations; only research rows are cached.
    w.pools.fighters[0] += 1;
    w.equipment.equipment_designs[1][0].plan.stats.insert("maximum_speed".into(), 375.0);
    check_source(&w);
    assert_eq!(service_source(&w, naval_air_rules()).totals[0][0], 18);
    assert_eq!(service_source(&w, naval_air_rules()).models[&42].as_ref().unwrap().stats.speed.to_bits(), 375.0f32.to_bits());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn aircraft_source_memo_native_exact_profile_probe_and_country_rewards() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native probe requires installed data");
    let mut groups = BTreeMap::<&[bool], usize>::new();
    for row in &w.research.researched {
        *groups.entry(row.as_slice()).or_default() += 1;
    }
    let distinct = groups.len();
    let mut multiplicities: Vec<_> = groups.values().copied().collect();
    multiplicities.sort_unstable();
    let before = aoww_core::sim::world_day::checksum(&w);
    reset_cache();
    let evaluations = check_source(&w);
    assert_eq!(evaluations, distinct * 5);
    assert!(evaluations < w.st.n_countries * 5, "native data must demonstrate genuine reuse");
    assert_eq!(check_source(&w), 0, "a second source reuses every row");
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "source construction is read-only");
    eprintln!(
        "aircraft representative cache native probe: countries={} full_profiles={} evaluations={} profile_multiplicities={:?}",
        w.st.n_countries, distinct, evaluations, multiplicities
    );
    drop(groups);
    // Same complete research key must NOT share a country's equipment rewards.
    assert!(w.st.n_countries >= 2);
    w.research.researched[1] = w.research.researched[0].clone();
    let (equipment, _) =
        w.st.equipment
            .aircraft
            .representative_model(&w.st.tech, &w.research.researched[0], AirWingType::Fighter)
            .expect("native fighter representative");
    let old = service_source(&w, naval_air_rules());
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse(&format!("add_equipment_bonus={{bonus={{{equipment}={{maximum_speed=0.25 instant=yes}}}}}}")).0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    let new = service_source(&w, naval_air_rules());
    check_source(&w);
    assert_ne!(stats_bits(new.anonymous[0][0]), stats_bits(old.anonymous[0][0]));
    assert_eq!(stats_bits(new.anonymous[1][0]), stats_bits(old.anonymous[1][0]));
}

fn full_save_bytes(w: &World) -> Vec<u8> {
    let path = aoww_core::testkit::TempSave::new("model-source-memo");
    aoww_core::sim::save_state::save_to(w, &path).expect("complete current-format save including Header");
    aoww_core::save::read(&path).expect("read actual complete save")
}
fn actual_reload(w: &World) -> World {
    let bytes = full_save_bytes(w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes.clone()).expect("actual complete reader validates fixture");
    assert_eq!(full_save_bytes(&loaded), bytes, "complete Header/state codec");
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(w));
    loaded
}
fn assert_world_bits(a: &World, b: &World) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(full_save_bytes(a), full_save_bytes(b));
    assert_eq!(a.air.air_service.aircraft_service.snapshot(), b.air.air_service.aircraft_service.snapshot());
    assert_eq!(a.pools.fuel, b.pools.fuel);
}

#[test]
fn aircraft_source_cache_accidents_1_8_full_header_reader_and_continuation() {
    let (mut w, unit, _, _) = aoww_core::testkit::carrier_raid_world();
    // Existing shared fixture creates the catalog/design/owned stock/assignment
    // through their legal APIs. Land the physical wing before training.
    land_carrier_air_wing(&mut w, unit.id);
    let index = w.air.wings.iter().position(|a| a.id == unit.id).unwrap();
    w.air.wings[index].mission = AirMission::Training;
    w.air.wings[index].days_in_zone = 90;
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_reliability = 1.0;
    d.air_accident_effect = 0.1;
    d.air_training_accidents = 0.0;
    reconcile_air_wing_names(&mut w);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    prepare_air_flights_day(&mut w);
    assert!(air_mission_assessment(&w, naval_air_rules(), &w.air.wings[index]).sorties > 0, "nonempty paid training case");
    // Establish validity BEFORE using it as any memo oracle.
    let initial = actual_reload(&w);
    assert_world_bits(&w, &initial);
    check_source(&initial);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = initial.clone();
    let mut b = initial.clone();
    let before = initial.pools.fighters[0];
    one.install(|| air_accidents(&mut a));
    eight.install(|| air_accidents(&mut b));
    assert!(a.pools.fighters[0] < before, "must exercise actual named-batch losses and commit");
    assert!(a.pools.fighters[0] > 0, "continuation retains a flying wing");
    assert_world_bits(&a, &b);
    let mut loaded = actual_reload(&a);
    for next in [&mut a, &mut b, &mut loaded] {
        next.day += 1;
        aoww_core::testkit::fuel_fixture_airports(next);
        prepare_air_flights_day(next);
    }
    one.install(|| air_accidents(&mut a));
    eight.install(|| air_accidents(&mut b));
    eight.install(|| air_accidents(&mut loaded));
    assert_world_bits(&a, &b);
    assert_world_bits(&a, &loaded);
    let _ = actual_reload(&loaded);
}

#[test]
fn aircraft_source_cache_tracks_world_clone_catalog_changes_and_empty_replacement() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("aoww-aircraft-projection-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("planes.txt"),
        "equipments={old={type=fighter year=1933 air_attack=5 air_defence=9 air_agility=30 maximum_speed=400} new={type=fighter year=1940 air_attack=12 air_defence=9 air_agility=30 maximum_speed=400}}",
    )
    .unwrap();
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    data.equipment.aircraft = aoww_core::aircraft_data::AircraftData::load(&root);
    data.tech = aoww_core::tech::TechData {
        techs: vec![aoww_core::tech::Technology { id: "unlock".into(), enables: vec!["old".into()], ..Default::default() }],
        ..Default::default()
    };
    let original = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    reset_cache();
    let query = |world: &World| {
        REPRESENTATIVE_CACHE.with(|c| {
            let mut c = c.borrow_mut();
            c.ensure_world(&world.st);
            c.with_row(world, naval_air_rules(), 0, &[true], |row| row[0].clone())
        })
    };
    assert_eq!(query(&original).unwrap().0, "old");
    let mut changed = original.clone();
    assert_eq!(query(&changed).unwrap().1.attack, 5.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    Arc::make_mut(&mut Arc::make_mut(&mut changed.st).tech).techs[0].enables[0] = "new".into();
    assert_eq!(query(&changed).unwrap().0, "new");
    assert_eq!(query(&changed).unwrap().1.attack, 12.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    assert_eq!(query(&original).unwrap().0, "old", "a cloned World's catalog mutation cannot alter its source World");
    Arc::make_mut(&mut Arc::make_mut(&mut changed.st).tech).techs.clear();
    assert!(query(&changed).is_none(), "an empty replacement catalog must not reuse a prior row");
    assert_eq!(query(&original).unwrap().1.attack, 5.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn aircraft_source_cache_survives_clones_and_unrelated_defines_but_not_catalog_copies() {
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    reset_cache();
    check_source(&w);
    assert_eq!(check_source(&w), 0, "repeated sources reuse rows");
    let mut clone = w.clone();
    assert_eq!(check_source(&clone), 0, "same immutable catalog leaves are shared by World copies");
    clone.pools.fighters[0] += 7;
    assert_eq!(service_source(&clone, naval_air_rules()).totals[0][0], w.pools.fighters[0] as i64 + 7, "totals stay live");
    // Query-only malformed design records: named duplicate-ID precedence and live
    // errors come from the designs, never from the row cache.
    let mut d = equipment_designs::EquipmentDesign { id: 42, kind: Some(EquipmentType::Fighter), ..Default::default() };
    d.plan.stats = BTreeMap::from([("air_defence".into(), 10.0), ("air_agility".into(), 20.0), ("maximum_speed".into(), 300.0)]);
    clone.equipment.equipment_designs[0].push(d.clone());
    d.kind = Some(EquipmentType::Cas);
    d.plan.stats.remove("air_defence");
    clone.equipment.equipment_designs[1].push(d);
    check_source(&clone);
    assert!(matches!(service_source(&clone, naval_air_rules()).models[&42], Err(ModelIssue::MissingStat("air_defence"))));
    clone.equipment.equipment_designs[1][0].plan.stats.insert("air_defence".into(), 31.0);
    check_source(&clone);
    assert_eq!(service_source(&clone, naval_air_rules()).models[&42].as_ref().unwrap().creator, 1);
    // Neither the whole Static allocation nor unrelated defines are a key.
    let equipment = Arc::clone(&w.st.equipment);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines).air_accident_effect += 0.01;
    assert!(Arc::ptr_eq(&equipment, &w.st.equipment));
    assert_eq!(check_source(&w), 0);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs.clear();
    assert!(check_source(&w) > 0, "tech copy-on-write invalidates");
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).equipment).aircraft = Default::default();
    assert!(check_source(&w) > 0, "catalog copy-on-write invalidates");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn aircraft_source_cache_native_hits_research_rewards_and_live_snapshots() {
    let (mut w, _) = aoww_core::testkit::real_world(WarMode::None).expect("native cache probe requires installed data");
    reset_cache();
    let cold = check_source(&w);
    let warm = check_source(&w);
    assert!(cold > 0);
    assert_eq!(warm, 0, "real repeated sources must reuse every row");
    let old = service_source(&w, naval_air_rules());
    let (equipment, _) =
        w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[0], AirWingType::Fighter).expect("native fighter");
    let script = aoww_core::pdx::Script::from_block(
        &aoww_core::pdx::parse(&format!("add_equipment_bonus={{bonus={{{equipment}={{maximum_speed=0.25 instant=yes}}}}}}")).0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, 0);
    assert_eq!(check_source(&w), 0, "a reward is per country, not part of the row");
    assert_ne!(
        stats_bits(service_source(&w, naval_air_rules()).anonymous[0][0]),
        stats_bits(old.anonymous[0][0]),
        "country reward stays live on a hit"
    );
    w.research.researched[0][0] = !w.research.researched[0][0];
    check_source(&w);
    w.research.researched[0].push(false);
    check_source(&w);
}

#[test]
fn aircraft_source_cache_step_day_1_8_full_header_reader_and_continuation() {
    let (mut w, unit, _, _) = aoww_core::testkit::carrier_raid_world();
    land_carrier_air_wing(&mut w, unit.id);
    let index = w.air.wings.iter().position(|a| a.id == unit.id).unwrap();
    w.air.wings[index].mission = AirMission::Training;
    w.air.wings[index].days_in_zone = 90;
    let d = Arc::make_mut(&mut Arc::make_mut(&mut w.st).defines);
    d.air_accident_chance_base = 100.0;
    d.air_accident_balance = 1.0;
    d.air_accident_reliability = 1.0;
    d.air_accident_effect = 0.1;
    d.air_training_accidents = 0.0;
    reconcile_air_wing_names(&mut w);
    aoww_core::testkit::fuel_fixture_airports(&mut w);
    prepare_air_flights_day(&mut w);
    assert!(air_mission_assessment(&w, naval_air_rules(), &w.air.wings[index]).sorties > 0);
    let initial = actual_reload(&w);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let mut a = initial.clone();
    let mut b = initial;
    one.install(|| aoww_core::sim::world_day::step_day(&mut a));
    eight.install(|| aoww_core::sim::world_day::step_day(&mut b));
    assert_world_bits(&a, &b);
    let mut loaded = actual_reload(&a);
    one.install(|| aoww_core::sim::world_day::step_day(&mut a));
    eight.install(|| {
        aoww_core::sim::world_day::step_day(&mut b);
        aoww_core::sim::world_day::step_day(&mut loaded);
    });
    assert_world_bits(&a, &b);
    assert_world_bits(&a, &loaded);
    let _ = actual_reload(&loaded);
}

type RepresentativeBits = Option<(String, [u32; 4])>;
fn model_bits(model: Option<(String, aoww_core::aircraft_data::AirStats)>) -> RepresentativeBits {
    model.map(|(name, s)| (name, [s.attack.to_bits(), s.defence.to_bits(), s.agility.to_bits(), s.speed.to_bits()]))
}
/// A fresh projection that shares neither the thread row cache nor the prepared binding.
fn fresh_model(w: &World, country: usize, role: AirWingType) -> RepresentativeBits {
    model_bits(w.st.equipment.aircraft.representative_model(&w.st.tech, &w.research.researched[country], role))
}
/// Every (country, role) answer of the hourly memo, twice (fill, then hit),
/// against a fresh projection; returns the evaluations the memo needed.
fn check_cached_models(w: &World) -> usize {
    take_evaluations();
    for (c, research) in w.research.researched.iter().enumerate() {
        let owner = CountryId(aoww_types::cast::to_u16(c));
        for role in SERVICE_SOURCE_ROLES {
            let fresh = fresh_model(w, c, role);
            for _ in 0..2 {
                assert_eq!(
                    model_bits(cached_representative_model(w, naval_air_rules(), owner, research, role)),
                    fresh,
                    "country {c} role {role:?}"
                );
            }
        }
    }
    take_evaluations()
}

#[test]
fn hourly_representative_memo_matches_fresh_models_across_research_and_catalog_edits() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("aoww-hourly-representative-{}-{nonce}", std::process::id()));
    let catalog = |dir: &str, old_attack: u32| {
        let path = root.join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("planes.txt"),
            format!(
                "equipments={{old={{type=fighter year=1933 air_attack={old_attack} air_defence=9 air_agility=30 maximum_speed=400}} \
                 new={{type=fighter year=1940 air_attack=12 air_defence=9 air_agility=30 maximum_speed=400}} \
                 cas1={{type=cas year=1936 air_attack=3 air_defence=8 air_agility=20 maximum_speed=300}}}}"
            ),
        )
        .unwrap();
        aoww_core::aircraft_data::AircraftData::load(&path)
    };
    let mut data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    data.equipment.aircraft = catalog("first", 5);
    data.tech = aoww_core::tech::TechData {
        techs: vec![
            aoww_core::tech::Technology { id: "early".into(), enables: vec!["old".into(), "cas1".into()], ..Default::default() },
            aoww_core::tech::Technology { id: "late".into(), enables: vec!["new".into()], ..Default::default() },
        ],
        ..Default::default()
    };
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    w.research.researched = vec![vec![true, false], vec![true, true]];
    let fighter = |w: &World, c: u16| {
        cached_representative_model(w, naval_air_rules(), CountryId(c), &w.research.researched[usize::from(c)], AirWingType::Fighter)
            .unwrap()
    };
    reset_cache();
    assert_eq!(check_cached_models(&w), 2 * SERVICE_SOURCE_ROLES.len(), "one row per distinct research vector");
    assert_eq!(check_cached_models(&w), 0, "every repeated (country, role) is a hit");
    assert_eq!((fighter(&w, 0).0, fighter(&w, 1).0), ("old".to_owned(), "new".to_owned()));
    // Research edited in place: the country's fast-path row no longer matches.
    w.research.researched[0][1] = true;
    assert_eq!(check_cached_models(&w), 0, "the new vector is the other country's row");
    assert_eq!(fighter(&w, 0).1.attack, 12.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    w.research.researched[1][0] = false;
    assert_eq!(check_cached_models(&w), SERVICE_SOURCE_ROLES.len());
    // Copy-on-write technology edit: the late unlock is gone for everyone.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).tech).techs[1].enables.clear();
    assert_eq!(check_cached_models(&w), 2 * SERVICE_SOURCE_ROLES.len(), "a new technology catalog resets the rows");
    assert_eq!((fighter(&w, 0).0, fighter(&w, 1).0), ("old".to_owned(), "old".to_owned()));
    // Copy-on-write aircraft catalog edit.
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).equipment).aircraft = catalog("second", 7);
    assert_eq!(check_cached_models(&w), 2 * SERVICE_SOURCE_ROLES.len(), "a new aircraft catalog resets the rows");
    assert_eq!(fighter(&w, 1).1.attack, 7.0 * aoww_data::defines::AIR_ATTACK_FACTOR as f32);
    // Each rayon worker fills its own rows with the same values.
    let expected: Vec<_> = (0..w.st.n_countries).flat_map(|c| SERVICE_SOURCE_ROLES.map(|role| fresh_model(&w, c, role))).collect();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let parallel: Vec<(usize, RepresentativeBits)> = eight.install(|| {
        use rayon::iter::{IntoParallelIterator, ParallelIterator};
        (0..expected.len() * 16)
            .into_par_iter()
            .map(|i| {
                let k = i % expected.len();
                let c = k / SERVICE_SOURCE_ROLES.len();
                let role = SERVICE_SOURCE_ROLES[k % SERVICE_SOURCE_ROLES.len()];
                let owner = CountryId(aoww_types::cast::to_u16(c));
                (k, model_bits(cached_representative_model(&w, naval_air_rules(), owner, &w.research.researched[c], role)))
            })
            .collect()
    });
    for (k, got) in parallel {
        assert_eq!(got, expected[k], "parallel entry {k}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

type DesignBits = (Option<Vec<(String, u64)>>, Vec<String>);
fn design_bits(design: &RepresentativeDesign) -> DesignBits {
    (design.stats.as_ref().map(|s| s.iter().map(|(k, v)| (k.clone(), v.to_bits())).collect()), design.categories.clone())
}
fn take_design_evaluations() -> usize {
    DESIGN_EVALUATIONS.with(|n| n.replace(0))
}
/// Every name's memo answer, twice (fill, then hit), against a fresh
/// evaluation; returns the evaluations the memo needed.
fn check_cached_designs(w: &World, names: &[&str]) -> usize {
    let fresh: Vec<_> = names.iter().map(|name| design_bits(&representative_design(w, name))).collect();
    take_design_evaluations();
    for (name, want) in names.iter().zip(&fresh) {
        for _ in 0..2 {
            assert_eq!(&design_bits(&cached_representative_design(w, name)), want, "equipment {name}");
        }
    }
    take_design_evaluations()
}

#[test]
fn hourly_representative_design_memo_matches_fresh_designs_across_catalog_edits() {
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("aoww-representative-design-{}-{nonce}", std::process::id()));
    let catalog = |dir: &str, fuel: &str| {
        let path = root.join(dir);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(
            path.join("planes.txt"),
            format!(
                "equipments={{plane_airframe={{is_archetype=yes type=fighter}} \
                 old={{archetype=plane_airframe year=1933 build_cost_ic=10 air_attack=5 air_defence=9 air_agility=30 \
                 maximum_speed=400 fuel_consumption={fuel} air_superiority=2 manpower=2}} \
                 new={{archetype=plane_airframe type={{fighter interceptor}} year=1940 build_cost_ic=12 air_attack=12 \
                 air_defence=9 air_agility=30 maximum_speed=400 fuel_consumption=1.25 manpower=2}} \
                 costless={{archetype=plane_airframe year=1936 air_attack=3 air_defence=8 air_agility=20 maximum_speed=300}}}}"
            ),
        )
        .unwrap();
        aoww_core::equipment::load(&path).unwrap()
    };
    let data = aoww_core::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let mut w = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 4, 0)), &data, WarMode::None, 1.0);
    Arc::make_mut(&mut w.st).equipment = Arc::new(catalog("first", "1.5"));
    // A resolving model, one with its own categories, a failing (costless)
    // model, an archetype and an unknown name.
    let names = ["old", "new", "costless", "plane_airframe", "missing"];
    let fuel = |w: &World| cached_representative_design(w, "old").stats.as_ref().and_then(|s| s.get("fuel_consumption").copied());
    reset_cache();
    take_design_evaluations();
    assert_eq!(check_cached_designs(&w, &names), names.len(), "one evaluation per name");
    assert_eq!(check_cached_designs(&w, &names), 0, "every repeated name is a hit");
    assert_eq!(fuel(&w), Some(1.5));
    assert!(cached_representative_design(&w, "costless").stats.is_none());
    assert!(cached_representative_design(&w, "plane_airframe").stats.is_none());
    assert_eq!(cached_representative_design(&w, "old").categories, ["fighter"]);
    assert_eq!(cached_representative_design(&w, "new").categories, ["fighter", "interceptor"]);
    assert!(cached_representative_design(&w, "missing").categories.is_empty());
    // A research edit only changes representative rows, never design entries.
    w.research.researched[0].push(true);
    let _ = cached_representative_model(&w, naval_air_rules(), CountryId(0), &w.research.researched[0], AirWingType::Fighter);
    assert_eq!(check_cached_designs(&w, &names), 0, "design entries survive research changes");
    // A write through `Arc::make_mut` by the only owner: the cache's `Weak`
    // pin moves the catalog to a new address, so no old entry can be served.
    let st = Arc::make_mut(&mut w.st);
    assert_eq!(Arc::strong_count(&st.equipment), 1, "the World is the catalog's only owner");
    *Arc::make_mut(&mut st.equipment) = catalog("second", "2.75");
    assert_eq!(check_cached_designs(&w, &names), names.len(), "an in-place catalog write resets the entries");
    assert_eq!(fuel(&w), Some(2.75));
    // A World clone shares the catalog allocation and its entries.
    let clone = w.clone();
    assert_eq!(check_cached_designs(&clone, &names), 0, "a World copy shares the pinned catalog");
    // Copy-on-write edit while the clone still shares the catalog.
    *Arc::make_mut(&mut Arc::make_mut(&mut w.st).equipment) = catalog("third", "3.5");
    assert_eq!(check_cached_designs(&w, &names), names.len(), "a copied equipment catalog resets the entries");
    assert_eq!(fuel(&w), Some(3.5));
    assert_eq!(fuel(&clone), Some(2.75), "the clone keeps its own catalog");
    // Each rayon worker fills its own entries with the same values.
    let expected: Vec<_> = names.iter().map(|name| design_bits(&representative_design(&w, name))).collect();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    let parallel: Vec<(usize, DesignBits)> = eight.install(|| {
        use rayon::iter::{IntoParallelIterator, ParallelIterator};
        (0..names.len() * 16)
            .into_par_iter()
            .map(|i| {
                let k = i % names.len();
                (k, design_bits(&cached_representative_design(&w, names[k])))
            })
            .collect()
    });
    for (k, got) in parallel {
        assert_eq!(got, expected[k], "parallel entry {k}");
    }
    std::fs::remove_dir_all(root).unwrap();
}
