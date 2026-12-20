//! Represented cumulative agency sources; not native upgrade lifetime parity.
use aoww_core::sim::CountryId;
use aoww_core::sim::cryptology::agency_starting_compliance_raw;
use aoww_core::sim::{Agency, NONE, WarMode, World};
use std::sync::Arc;

fn raw(text: &str) -> aoww_core::modifiers::FixedModifiers {
    aoww_core::modifiers::FixedModifiers::native_from_block(&aoww_core::pdx::parse(text).0, &Default::default())
}

fn world() -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).agencies.push(Default::default());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades.push(aoww_core::intelligence::UpgradeDef {
        level_modifiers: vec![
            [("starting_compliance".into(), 5.0)].into(),
            [("starting_compliance".into(), 2.0)].into(),
            Default::default(),
        ],
        level_native_modifiers: vec![
            raw("starting_compliance = 4.9999999"),
            raw("starting_compliance = 2.000019"),
            raw("starting_compliance = unresolved"),
        ],
        ..Default::default()
    });
    w.people.agency[0] = Some(Agency { created: true, upgrades: vec![(0, 1)], ..Default::default() });
    w
}

#[test]
fn agency_starting_compliance_raw_counts_completed_levels_and_created_agency_only() {
    let mut w = world();
    assert_eq!(agency_starting_compliance_raw(&w, CountryId(0)), Ok(499_999));
    assert_eq!(agency_starting_compliance_raw(&w, CountryId(1)), Ok(0));
    let agency = w.people.agency[0].as_mut().unwrap();
    agency.upgrades[0].1 = 2;
    agency.building = Some((0, 1)); // Pending third level does not publish its unresolved source.
    aoww_core::testkit::assert_world_unchanged!(w, assert_eq!(agency_starting_compliance_raw(&w, CountryId(0)), Ok(700_000)));
    w.people.agency[0].as_mut().unwrap().upgrades[0].1 = 3;
    assert!(agency_starting_compliance_raw(&w, CountryId(0)).is_err());
    w.people.agency[0].as_mut().unwrap().created = false;
    assert_eq!(agency_starting_compliance_raw(&w, CountryId(0)), Ok(0));
}

#[test]
fn agency_starting_compliance_raw_refuses_legacy_only_and_unit_merge_overflow() {
    let mut w = world();
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades[0].level_native_modifiers.clear();
    assert!(agency_starting_compliance_raw(&w, CountryId(0)).is_err());
    Arc::make_mut(&mut Arc::make_mut(&mut w.st).intel_data).upgrades[0].level_native_modifiers =
        vec![raw("starting_compliance = 92233720368547")];
    assert!(agency_starting_compliance_raw(&w, CountryId(0)).is_err());
    w.people.agency[0].as_mut().unwrap().upgrades[0].1 = 0;
    assert_eq!(agency_starting_compliance_raw(&w, CountryId(0)), Ok(0));
    assert!(agency_starting_compliance_raw(&w, CountryId(NONE)).is_err());
}

#[test]
fn creation_and_upgrade_finish_before_training_resumes() {
    use aoww_core::sim::Operative;
    use aoww_core::testkit::intel_host;
    use aoww_sim_intel::agency::advance_agency;

    let mut w = world();
    w.people.agency[0] =
        Some(Agency { operatives: vec![Operative { slot: 0, days_left: 1, ready: false, ..Default::default() }], ..Default::default() });
    let tick = |w: &mut World| advance_agency(intel_host(), w, 0, 1, 2);
    assert!(!tick(&mut w));
    let agency = w.people.agency[0].as_mut().unwrap();
    assert!(agency.created);
    agency.building = Some((0, 0));
    assert!(!tick(&mut w));
    assert!(!tick(&mut w));
    let agency = w.people.agency[0].as_ref().unwrap();
    assert_eq!(agency.upgrades, vec![(0, 1)]);
    assert_eq!(agency.operatives[0].days_left, 1);
    assert!(tick(&mut w));
    assert!(w.people.agency[0].as_ref().unwrap().operatives[0].ready);
}
