//! Actual operation publication, full-save retry and country-level ownership.
use aoww_core::testkit::steps::country_collaboration_raw;
use std::sync::Arc;

use aoww_core::intelligence::IntelData;
use aoww_core::intelligence::OperationDef;
use aoww_core::save::Bin;
use aoww_core::save::Header;
use aoww_core::sim::Agency;
use aoww_core::sim::Operative;
use aoww_core::sim::WarMode;
use aoww_core::sim::World;
use aoww_core::testkit::diplomacy::check_capitulations;
use aoww_world::types::RunningOperation;

fn fixture(extra: bool) -> World {
    let mut data = aoww_core::testkit::grid_data(12, 3, &["AAA", "BBB", "CCC"], 0, 20);
    data.installed_dlcs.insert("La Resistance".into());
    let mut intel = IntelData::default();
    intel.operations.push(OperationDef {
        id: "operation_collaboration_government".into(),
        operatives: 1,
        days: 1,
        risk_chance: 0.0,
        extra_chance: if extra { 1.0 } else { 0.0 },
        ..Default::default()
    });
    intel.operation_index.insert("operation_collaboration_government".into(), 0);
    data.intel_data = Arc::new(intel);
    let mut world = aoww_core::sim::new_world(Arc::new(aoww_core::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    world.people.agency[0] = Some(Agency {
        created: true,
        operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }],
        operations: vec![RunningOperation { def: 0, target: 1, days_left: 1, operatives: vec![0] }],
        collaboration: vec![(1, 100)],
        ..Default::default()
    });
    world
}

fn restored(source: &World) -> World {
    let mut saved = source.clone();
    let mut writer = Bin::writer();
    writer.header(&mut header(source));
    aoww_core::testkit::steps::state_all(&mut saved, &mut writer);
    let mut reader = Bin::reader(writer.written().unwrap());
    let mut read_header = Header::default();
    reader.header(&mut read_header);
    assert_eq!(read_header.countries, source.st.n_countries as u32);
    assert_eq!(read_header.states, source.st.states.len() as u32);
    let mut loaded = source.clone();
    aoww_core::testkit::steps::state_all(&mut loaded, &mut reader);
    reader.done().unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(source));
    loaded
}

fn header(world: &World) -> Header {
    aoww_core::testkit::steps::save_header(world)
}

#[test]
fn collaboration_operation_awards_shared_raw_once_after_full_save_retry() {
    for (extra, award) in [(false, 30_000), (true, 45_000)] {
        let mut original = fixture(extra);
        // A smallest script-number unit below the old Agency thousandths survives the award.
        let script = aoww_core::pdx::Script::from_block(
            &aoww_core::pdx::parse("set_collaboration = { target = BBB value = 0.00001 }").0,
            &Default::default(),
        );
        aoww_core::script::effect_dispatch::run_effects(&mut original, &script, 0);
        assert_eq!(country_collaboration_raw(&original, 0, 1).unwrap(), 1);
        let mut loaded = restored(&original);
        aoww_core::testkit::steps::tick_intel(&mut original);
        aoww_core::testkit::steps::tick_intel(&mut loaded);
        assert_eq!(country_collaboration_raw(&original, 0, 1).unwrap(), 1 + award);
        assert_eq!(country_collaboration_raw(&original, 1, 0).unwrap(), 0);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&original));
        assert!(original.people.agency[0].as_ref().unwrap().operations.is_empty());
        let once = country_collaboration_raw(&original, 0, 1).unwrap();
        aoww_core::testkit::steps::tick_intel(&mut original);
        assert_eq!(country_collaboration_raw(&original, 0, 1).unwrap(), once);
        let mut loaded = restored(&original);
        loaded.people.agency[0] = None;
        assert_eq!(country_collaboration_raw(&loaded, 0, 1).unwrap(), once);
        // Recreating an agency cannot resurrect its old thousandths projection.
        loaded.people.agency[0] = Some(Agency { created: true, collaboration: vec![(1, 900)], ..Default::default() });
        assert_eq!(country_collaboration_raw(&loaded, 0, 1).unwrap(), once);
    }
}

#[test]
fn collaboration_operation_disabled_feature_keeps_legacy_value_without_allocating_raw() {
    let mut world = fixture(false);
    Arc::make_mut(&mut world.st).installed_dlcs.clear();
    aoww_core::testkit::steps::tick_intel(&mut world);
    assert!(world.occupation.country_collaboration.is_empty());
    assert_eq!(country_collaboration_raw(&world, 0, 1).unwrap(), 10_000);
    assert!(world.people.agency[0].as_ref().unwrap().operations.is_empty());
}

#[test]
fn collaboration_country_status_without_agency_drives_surrender_and_captured_compliance() {
    let mut world = fixture(false);
    world.people.agency[0] = None;
    let provinces: Vec<_> = world.controller.iter().enumerate().filter_map(|(p, &owner)| (owner == 1).then_some(p)).collect();
    assert!(provinces.len() >= 2);
    let lost = world.capital[1].index();
    let retained = *provinces.iter().find(|&&p| p != lost).unwrap();
    world.controller[lost] = aoww_types::CountryId(0);
    world.wars.declare(0, 1);
    let taken: Vec<_> = world.state_owner.iter().enumerate().filter_map(|(i, &owner)| (owner == 1).then_some(i)).collect();
    for &state in &taken {
        world.occupation.state_compliance[state] = 0;
        world.occupation.state_compliance_owner[state] = 1;
    }
    let st = Arc::make_mut(&mut world.st);
    st.vp.fill(0);
    st.vp[retained] = 40;
    st.start_vp[1] = 100;
    let defines = Arc::make_mut(&mut st.defines);
    defines.collab_surrender_reduction = 0.5;
    defines.collab_compliance = 0.8;
    let mut no_collaboration = world.clone();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut no_collaboration, 0, 1, 0).unwrap();
    aoww_core::testkit::steps::set_country_collaboration_raw(&mut world, 0, 1, 100_000).unwrap();
    check_capitulations(&mut no_collaboration);
    assert!(no_collaboration.alive[1], "40% held exceeds the ordinary 30% capitulation threshold");
    check_capitulations(&mut world);
    assert!(!world.alive[1], "full country collaboration raises this existing formula's threshold to 60%");
    for state in taken {
        assert_eq!(world.state_owner[state], 0);
        assert_eq!(world.occupation.state_compliance_owner[state], 0);
        assert_eq!(world.occupation.state_compliance[state], 8_000);
    }
    assert!(world.people.agency[0].is_none());
}
