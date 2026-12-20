use super::*;
use crate::defines::AIR_ATTACK_FACTOR;

#[derive(Clone, Default)]
struct MockTech {
    entries: Vec<(Vec<String>, Vec<String>)>,
}

impl TechUnlockSource for MockTech {
    fn for_each_unlock(&self, f: &mut dyn FnMut(u16, &[String], &[String])) {
        for (idx, (enables, enables_modules)) in self.entries.iter().enumerate() {
            f(idx as u16, enables, enables_modules);
        }
    }
}

fn fixed_catalog() -> AircraftData {
    let mut data = AircraftData::default();
    for (id, year, attack) in [("old", 1933, 5.0), ("new", 1940, 12.0)] {
        data.defs.insert(
            id.into(),
            Def { year, ty: Some("fighter".into()), stats: [Some(attack), Some(9.0), Some(30.0), Some(400.0)], ..Default::default() },
        );
    }
    data
}

fn catalog_tech(equipment: &str) -> MockTech {
    MockTech { entries: vec![(vec![equipment.into()], Vec::new())] }
}

fn build_count(data: &AircraftData) -> usize {
    data.projection_builds.load(std::sync::atomic::Ordering::Relaxed)
}

#[test]
fn aircraft_data_borrowed_queries_follow_each_catalog_in_both_directions() {
    let data = fixed_catalog();
    let first = catalog_tech("old");
    let second = catalog_tech("new");
    for (tech, expected, attack) in [(&first, "old", 5.0), (&second, "new", 12.0), (&first, "old", 5.0)] {
        let (id, stats) = data.representative_model(tech, &[true], AirWingRole::Fighter).unwrap();
        assert_eq!(id, expected);
        assert_eq!(stats.attack, attack * AIR_ATTACK_FACTOR as f32);
    }
    assert_eq!(build_count(&data), 3);
}

#[test]
fn aircraft_data_borrowed_queries_observe_in_place_unlock_changes() {
    let data = fixed_catalog();
    let mut tech = catalog_tech("old");
    assert_eq!(data.representative_model(&tech, &[true], AirWingRole::Fighter).unwrap().0, "old");
    // Neither the catalog length nor the entry object changes identity.
    tech.entries[0].0[0] = "new".into();
    assert_eq!(data.representative_model(&tech, &[true], AirWingRole::Fighter).unwrap().0, "new");
    assert_eq!(data.representative(&tech, &[true], AirWingRole::Fighter).attack, 12.0 * AIR_ATTACK_FACTOR as f32);
}

#[test]
fn aircraft_data_empty_catalog_does_not_hide_later_unlocks() {
    let data = fixed_catalog();
    let mut tech = MockTech::default();
    assert!(data.representative_model(&tech, &[], AirWingRole::Fighter).is_none());
    tech = catalog_tech("new");
    assert_eq!(data.representative_model(&tech, &[true], AirWingRole::Fighter).unwrap().0, "new");
    tech.entries.clear();
    assert_eq!(data.representative(&tech, &[], AirWingRole::Fighter), AircraftStats::NEUTRAL);
}

#[test]
fn aircraft_data_shared_projection_reuses_immutable_leases_and_rebinds_after_cow() {
    let data = fixed_catalog();
    let mut tech = Arc::new(catalog_tech("old"));
    assert_eq!(data.representative_model_shared(&tech, &[true], AirWingRole::Fighter).unwrap().0, "old");
    assert!(Arc::get_mut(&mut tech).is_none(), "the cached projection must retain its immutable catalog lease");
    for research in [&[true][..], &[false][..]] {
        for role in [AirWingRole::Fighter, AirWingRole::CAS, AirWingRole::Transport] {
            let _ = data.representative_model_shared(&tech, research, role);
        }
    }
    assert_eq!(build_count(&data), 1, "research membership and role do not rebuild catalog projections");
    Arc::make_mut(&mut tech).entries[0].0[0] = "new".into();
    assert_eq!(data.representative_shared(&tech, &[true], AirWingRole::Fighter).attack, 12.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 2);
    let previous = Arc::new(catalog_tech("old"));
    assert_eq!(data.representative_model_shared(&previous, &[true], AirWingRole::Fighter).unwrap().0, "old");
    assert_eq!(data.representative_model_shared(&tech, &[true], AirWingRole::Fighter).unwrap().0, "new");
    assert_eq!(build_count(&data), 4, "a bounded last binding can return to an earlier live catalog");
}

#[test]
fn aircraft_data_clone_starts_unbound_and_keeps_catalog_changes_isolated() {
    let data = fixed_catalog();
    let first = Arc::new(catalog_tech("old"));
    assert_eq!(data.representative_model_shared(&first, &[true], AirWingRole::Fighter).unwrap().0, "old");
    let clone = data.clone();
    assert!(clone.prepared.lock().unwrap().is_none());
    assert_eq!(build_count(&clone), 0);
    assert!(Arc::ptr_eq(&data.issues, &clone.issues), "diagnostic sharing preserves the existing Clone behavior");
    let mut changed = first.as_ref().clone();
    changed.entries[0].0[0] = "new".into();
    let changed = Arc::new(changed);
    assert_eq!(clone.representative_model_shared(&changed, &[true], AirWingRole::Fighter).unwrap().0, "new");
    assert_eq!(data.representative_model_shared(&first, &[true], AirWingRole::Fighter).unwrap().0, "old");
    assert_eq!((build_count(&data), build_count(&clone)), (1, 1));
}

#[test]
fn aircraft_data_shared_projection_keeps_concurrent_catalog_results_separate() {
    let data = fixed_catalog();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for (id, attack) in [("old", 5.0), ("new", 12.0)] {
            let data = &data;
            let start = &start;
            scope.spawn(move || {
                let tech = Arc::new(catalog_tech(id));
                start.wait();
                for _ in 0..64 {
                    let (selected, stats) = data.representative_model_shared(&tech, &[true], AirWingRole::Fighter).unwrap();
                    assert_eq!(selected, id);
                    assert_eq!(stats.attack, attack * AIR_ATTACK_FACTOR as f32);
                    std::thread::yield_now();
                }
            });
        }
    });
}

#[test]
fn aircraft_data_shared_projection_recovers_completed_binding_after_poison() {
    let data = fixed_catalog();
    let first = Arc::new(catalog_tech("old"));
    assert_eq!(data.representative_shared(&first, &[true], AirWingRole::Fighter).attack, 5.0 * AIR_ATTACK_FACTOR as f32);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = data.prepared.lock().unwrap();
        panic!("prepared cache poison witness");
    }));
    assert!(panic.is_err());
    assert_eq!(data.representative_shared(&first, &[true], AirWingRole::Fighter).attack, 5.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 1);
    let second = Arc::new(catalog_tech("new"));
    assert_eq!(data.representative_shared(&second, &[true], AirWingRole::Fighter).attack, 12.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 2);
}

#[test]
fn aircraft_data_module_gate_changes_share_one_projection_per_query() {
    let mut data = AircraftData::default();
    data.defs.insert(
        "plane".into(),
        Def {
            ty: Some("fighter".into()),
            stats: [None, Some(9.0), Some(30.0), Some(400.0)],
            defaults: Some(BTreeMap::from([("fixed_main_weapon_slot".into(), "gun1".into())])),
            slots: Some(BTreeMap::from([("fixed_main_weapon_slot".into(), BTreeSet::from(["fighter_weapon".into()]))])),
            ..Default::default()
        },
    );
    for (id, attack) in [("gun1", 5.0), ("gun2", 12.0)] {
        data.modules.insert(
            id.into(),
            Module { category: Some("fighter_weapon".into()), add: [Some(attack), None, None, None], ..Default::default() },
        );
    }
    let mut tech = catalog_tech("plane");
    tech.entries.push((Vec::new(), vec!["gun2".into()]));
    assert_eq!(data.representative(&tech, &[true, false], AirWingRole::Fighter).attack, 5.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 1, "inner slot and module gates must share the query's projection");
    let mut shared = Arc::new(tech.clone());
    assert_eq!(data.representative_shared(&shared, &[true, false], AirWingRole::Fighter).attack, 5.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 2);
    tech.entries[1].1.clear();
    assert_eq!(data.representative(&tech, &[true, false], AirWingRole::Fighter).attack, 12.0 * AIR_ATTACK_FACTOR as f32);
    Arc::make_mut(&mut shared).entries[1].1.clear();
    assert_eq!(data.representative_shared(&shared, &[true, false], AirWingRole::Fighter).attack, 12.0 * AIR_ATTACK_FACTOR as f32);
    assert_eq!(build_count(&data), 4);
}
