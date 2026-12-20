use super::*;

fn fleet() -> SearchIdentity {
    SearchIdentity { target: SearchTarget::SurfaceFleet(7), owner: 2, zone: 0, members: vec![11, 12], anonymous_revision: 0 }
}
fn sub(id: u64) -> SearchIdentity {
    SearchIdentity { target: SearchTarget::Submarine(id), owner: 2, zone: 0, members: vec![id], anonymous_revision: 0 }
}
fn hostile(a: u16, b: u16) -> bool {
    a < 2 && b == 2
}
fn input(identity: SearchIdentity, increment: f64, observations: [Option<ContactQuality>; 2]) -> SearchHourInput {
    SearchHourInput { observer: 0, identity, hourly_progress_percent: increment, observations }
}
fn step(runtime: &mut NavalSearchRuntime, hour: u64, inputs: &[SearchHourInput]) {
    let identities: Vec<_> = inputs.iter().map(|r| r.identity.clone()).collect();
    runtime.advance_hour(hour, &SearchRules::default(), inputs, |t| identities.iter().find(|i| i.target == t).cloned(), hostile).unwrap();
}
#[test]
fn observer_scatter_checks_width_and_keeps_duplicate_order() {
    assert!(scatter_by_observer(&[], 0).is_none());
    let mut rows = vec![input(sub(1), 0.0, [None; 2]); 128];
    for (i, row) in rows.iter_mut().enumerate() {
        row.observer = (i % 3) as u16;
        row.hourly_progress_percent = i as f64;
    }
    assert!(scatter_by_observer(&rows, 2).is_none());
    let mut expected: Vec<_> = rows.iter().collect();
    expected.sort_by_key(|r| (r.observer, r.identity.target));
    assert!(ordered_inputs(&rows).into_iter().zip(expected).all(|(a, b)| std::ptr::eq(a, b)));
    rows[0].observer = u16::MAX;
    assert_eq!(ordered_inputs(&rows).last().unwrap().observer, u16::MAX);
}

#[test]
fn ordered_batch_matches_fallback_with_interleaved_inserts_and_duplicate_rejection() {
    let mut rows = Vec::new();
    for id in 1..=160 {
        for observer in [1, 0] {
            let mut row = input(sub(id), 10.0, [None; 2]);
            row.observer = observer;
            rows.push(row);
        }
    }
    let mut a = NavalSearchRuntime::default();
    let mut b = a.clone();
    for day in 0..3 {
        let mut subset: Vec<_> = rows.iter().enumerate().filter(|(i, _)| (i + day) % 3 != 0).map(|(_, r)| r.clone()).collect();
        let resolve = |key| rows.iter().find(|r| r.identity.target == key).map(|r| r.identity.clone());
        a.advance_hour(day as u64, &SearchRules::default(), &subset, resolve, hostile).unwrap();
        subset.reverse();
        b.advance_hour(day as u64, &SearchRules::default(), &subset, resolve, hostile).unwrap();
        assert_eq!(a, b);
    }
    assert_eq!(a.contacts.len(), rows.len());
    assert!(a.contacts.iter().all(|r| r.progress_percent == 20.0));
    let before = a.clone();
    rows.push(rows.last().unwrap().clone());
    assert_eq!(a.advance_hour(3, &SearchRules::default(), &rows, |_| None, hostile), Err("duplicate hourly naval search target"));
    assert_eq!(a, before);
    rows[0].observer = u16::MAX;
    let sorted = ordered_inputs(&rows);
    assert!(sorted.is_sorted_by_key(|r| (r.observer, r.identity.target)));
}

fn access(runtime: &NavalSearchRuntime, identity: &SearchIdentity, hour: u64, action: SearchAccess) -> bool {
    runtime.allows(0, identity, hour, action, &SearchRules::default(), hostile, |_, _| false, |_, _| false)
}

#[test]
fn naval_search_draft_sources_sum_before_separate_native_curves_and_anonymous_no_proxy() {
    let rules = SearchRules::default();
    let sources = SearchSources {
        radar_fraction: 0.5,
        navy_detection: vec![2.0, 3.0],
        plane_detection: vec![(50, 4.0, 1.0), (100, 2.0, 1.5)],
        decryption_fraction: -0.25,
    };
    let parts = sources.parts(&rules, false).unwrap();
    assert_eq!(parts.base, 1.0);
    assert_eq!(parts.radar, 2.5);
    assert_eq!(parts.decryption, -2.5);
    assert_eq!(parts.navy.to_bits(), (10.0 * (2.0 / (1.0 + (-0.5f64).exp()) - 1.0)).to_bits());
    assert_eq!(parts.air.to_bits(), (20.0 * (2.0 / (1.0 + (-0.125f64).exp()) - 1.0)).to_bits());
    assert_ne!(parts.navy.to_bits(), (10.0 * (logistic(0.2) + logistic(0.3))).to_bits());
    assert!(sources.parts(&rules, true).is_err());
    let anonymous = SearchSources { navy_detection: Vec::new(), ..sources };
    let anonymous = anonymous.parts(&rules, true).unwrap();
    assert_eq!(anonymous.navy, 0.0);
    assert_eq!(anonymous.air, parts.air);
    assert_eq!(SearchSources::default().parts(&rules, false).unwrap().navy, 0.0);
    assert_eq!(SearchSources::default().parts(&rules, false).unwrap().air, 0.0);
}

#[test]
fn naval_search_draft_actual_hour_accumulation_gates_and_duplicate_hour_no_work() {
    let mut runtime = NavalSearchRuntime::default();
    let identity = fleet();
    step(&mut runtime, 0, &[input(identity.clone(), 10.0, [Some(ContactQuality::Low), None])]);
    assert!(!access(&runtime, &identity, 0, SearchAccess::SeaAirStrike));
    assert!(!access(&runtime, &identity, 0, SearchAccess::NewNavalBattle));
    let before = runtime.clone();
    step(&mut runtime, 0, &[input(identity.clone(), 90.0, [Some(ContactQuality::Exact), None])]);
    assert_eq!(runtime, before);
    step(&mut runtime, 1, &[input(identity.clone(), 0.01, [Some(ContactQuality::Low), None])]);
    assert!(access(&runtime, &identity, 1, SearchAccess::SeaAirStrike));
    assert!(!access(&runtime, &identity, 1, SearchAccess::NewNavalBattle));
    step(&mut runtime, 2, &[input(identity.clone(), 100.0, [Some(ContactQuality::Exact), None])]);
    assert_eq!(runtime.contacts[0].progress_percent, 100.0);
    assert!(access(&runtime, &identity, 2, SearchAccess::NewNavalBattle));
}

#[test]
fn naval_search_draft_ordinary_and_air_quality_step_independently_across_midnight() {
    let mut runtime = NavalSearchRuntime::default();
    let identity = fleet();
    let rules = SearchRules::default();
    step(&mut runtime, 23, &[input(identity.clone(), 100.0, [Some(ContactQuality::Exact), Some(ContactQuality::Exact)])]);
    let record = &runtime.contacts[0];
    for (hour, expected) in [
        (26, ContactQuality::Exact),
        (27, ContactQuality::Exact),
        (34, ContactQuality::Exact),
        (35, ContactQuality::Medium),
        (47, ContactQuality::Low),
        (59, ContactQuality::None),
    ] {
        assert_eq!(runtime.quality(record, hour, &rules), expected, "hour {hour}");
    }
    assert!(access(&runtime, &identity, 58, SearchAccess::SeaAirStrike));
    assert!(!access(&runtime, &identity, 59, SearchAccess::SeaAirStrike));
    let mut ordinary = runtime.clone();
    ordinary.contacts[0].observations[1] = None;
    for (hour, expected) in
        [(26, ContactQuality::Exact), (27, ContactQuality::Medium), (31, ContactQuality::Low), (35, ContactQuality::None)]
    {
        assert_eq!(ordinary.quality(&ordinary.contacts[0], hour, &rules), expected);
    }
    step(&mut runtime, 35, &[input(identity, 0.01, [Some(ContactQuality::Exact), None])]);
    assert_eq!(runtime.contacts[0].observations[1].unwrap().hour, 23, "ordinary refresh must not extend aviation clock");
    assert_eq!(runtime.quality(&runtime.contacts[0], 38, &rules), ContactQuality::Exact);
}

#[test]
fn naval_search_draft_live_faction_and_direct_subject_share_without_copy_or_peace_access() {
    let mut runtime = NavalSearchRuntime::default();
    let identity = fleet();
    let rules = SearchRules::default();
    step(&mut runtime, 0, &[input(identity.clone(), 100.0, [Some(ContactQuality::Exact), None])]);
    let saved = runtime.clone();
    assert!(runtime.allows(1, &identity, 0, SearchAccess::NewNavalBattle, &rules, hostile, |a, b| a == 1 && b == 0, |_, _| false));
    assert!(!runtime.allows(1, &identity, 0, SearchAccess::NewNavalBattle, &rules, hostile, |_, _| false, |_, _| false));
    assert!(runtime.allows(1, &identity, 0, SearchAccess::NewNavalBattle, &rules, hostile, |_, _| false, |a, b| a == 0 && b == 1));
    assert!(runtime.allows(1, &identity, 0, SearchAccess::NewNavalBattle, &rules, hostile, |_, _| false, |a, b| a == 1 && b == 0));
    assert!(!runtime.allows(3, &identity, 0, SearchAccess::NewNavalBattle, &rules, hostile, |_, _| true, |_, _| true));
    assert_eq!(runtime, saved, "sharing is a read-only real-time query, not a beneficiary progress copy");
}

#[test]
fn naval_search_draft_surface_contact_never_discovers_same_fleet_sub_or_next_sub() {
    let mut runtime = NavalSearchRuntime::default();
    let surface = fleet();
    let first = sub(12);
    let second = sub(13);
    let rules = SearchRules::default();
    step(&mut runtime, 0, &[input(surface.clone(), 100.0, [Some(ContactQuality::Exact), None])]);
    assert!(!runtime.submarine_observed(0, &first, 0, &rules, hostile, |_, _| false, |_, _| false));
    // Explicit progress without an actual observation also fails the ASW gate.
    step(&mut runtime, 1, &[input(surface, 0.01, [None; 2]), input(first.clone(), 100.0, [None; 2])]);
    assert!(!runtime.submarine_observed(0, &first, 1, &rules, hostile, |_, _| false, |_, _| false));
    step(&mut runtime, 2, &[input(first.clone(), 0.01, [None, Some(ContactQuality::Exact)])]);
    assert!(runtime.submarine_observed(1, &first, 2, &rules, hostile, |_, _| true, |_, _| false));
    assert!(!runtime.submarine_observed(1, &second, 2, &rules, hostile, |_, _| true, |_, _| false));
    assert!(!runtime.submarine_observed(1, &first, 38, &rules, hostile, |_, _| true, |_, _| false));
}

#[test]
fn naval_search_draft_move_split_merge_transfer_sink_invalidate_actual_identity() {
    let original = fleet();
    let mut runtime = NavalSearchRuntime::default();
    step(&mut runtime, 0, &[input(original.clone(), 100.0, [Some(ContactQuality::Exact), None])]);
    let saved = runtime.clone();
    for changed in [
        SearchIdentity { zone: 1, ..original.clone() },
        SearchIdentity { members: vec![11], ..original.clone() },
        SearchIdentity { members: vec![11, 12, 13], ..original.clone() },
        SearchIdentity { owner: 1, ..original.clone() },
    ] {
        let mut candidate = saved.clone();
        candidate.reconcile(|_| Some(changed.clone()), hostile);
        assert!(candidate.contacts.is_empty());
    }
    runtime.reconcile(|_| None, hostile);
    assert!(runtime.contacts.is_empty());
    let mut regrouped = saved.clone();
    regrouped.invalidate_fleet(7);
    assert!(regrouped.contacts.is_empty(), "split then merge must reset even if final membership is unchanged");
    let moved = SearchIdentity { zone: 1, ..original };
    step(&mut runtime, 1, &[input(moved, 0.01, [None; 2])]);
    assert_eq!(runtime.contacts[0].progress_percent, 0.01, "new identity starts fresh, without inherited exact contact");
}

#[test]
fn naval_search_draft_invalid_batch_is_atomic_and_sorted_inputs_are_identical() {
    let mut runtime = NavalSearchRuntime::default();
    let rules = SearchRules::default();
    let a = fleet();
    let b = sub(12);
    let good = input(a.clone(), 30.0, [Some(ContactQuality::Low), None]);
    let bad = input(b.clone(), f64::NAN, [None; 2]);
    assert!(
        runtime
            .advance_hour(0, &rules, &[good.clone(), bad], |t| if t == a.target { Some(a.clone()) } else { Some(b.clone()) }, hostile)
            .is_err()
    );
    assert_eq!(runtime, NavalSearchRuntime::default());
    let other = input(b, 20.0, [None, Some(ContactQuality::Low)]);
    let mut reverse = NavalSearchRuntime::default();
    step(&mut runtime, 0, &[good.clone(), other.clone()]);
    step(&mut reverse, 0, &[other, good]);
    assert_eq!(runtime, reverse);
    assert!(runtime.validate(0, 3, 1, |t| runtime.contacts.iter().find(|r| r.identity.target == t).map(|r| r.identity.clone())).is_ok());
    let saved = runtime.clone();
    let duplicate = input(a, 0.01, [None; 2]);
    assert!(
        runtime
            .advance_hour(
                1,
                &rules,
                &[duplicate.clone(), duplicate],
                |t| saved.contacts.iter().find(|r| r.identity.target == t).map(|r| r.identity.clone()),
                hostile
            )
            .is_err()
    );
    assert_eq!(runtime, saved);
}

#[test]
fn naval_search_draft_empty_state_and_strict_parameter_validation() {
    let mut runtime = NavalSearchRuntime::default();
    let rules = SearchRules::default();
    assert!(!runtime.advance_hour(24, &rules, &[], |_| None, hostile).unwrap());
    assert_eq!(runtime, NavalSearchRuntime::default());
    assert!(runtime.validate(24, 3, 1, |_| None).is_ok());
    let invalid = SearchRules { drop_hours: [0, 12], ..rules };
    assert!(invalid.validate().is_err());
    assert_eq!(rules.quality_for_progress(10.0), ContactQuality::None);
    assert_eq!(rules.quality_for_progress(10.01), ContactQuality::Low);
    assert_eq!(rules.quality_for_progress(70.0), ContactQuality::Low);
    assert_eq!(rules.quality_for_progress(70.01), ContactQuality::Medium);
    assert_eq!(rules.quality_for_progress(100.0), ContactQuality::Exact);
}

#[test]
fn naval_search_zero_is_valid_without_relaxing_actual_identity() {
    for identity in [
        SearchIdentity { target: SearchTarget::SurfaceFleet(0), ..fleet() },
        SearchIdentity { target: SearchTarget::AnonymousFleet(0), members: vec![], anonymous_revision: 1, ..fleet() },
        SearchIdentity { target: SearchTarget::SurfaceShip(0), members: vec![0], ..fleet() },
        SearchIdentity { target: SearchTarget::Submarine(0), members: vec![0], ..fleet() },
    ] {
        assert!(identity_valid(&identity));
        let mut runtime = NavalSearchRuntime::default();
        step(&mut runtime, 0, &[input(identity.clone(), 100.0, [Some(ContactQuality::Exact), None])]);
        assert!(access(&runtime, &identity, 0, SearchAccess::NewNavalBattle));
        let mut target = identity.target;
        let mut writer = Bin::writer();
        target.state(&mut writer);
        let mut reader = Bin::reader(writer.written().unwrap());
        let mut restored = SearchTarget::Invalid;
        restored.state(&mut reader);
        reader.done().unwrap();
        assert_eq!(restored, identity.target);
    }
    assert!(!identity_valid(&SearchIdentity { target: SearchTarget::Invalid, members: vec![0], ..fleet() }));
    assert!(!identity_valid(&SearchIdentity { target: SearchTarget::Submarine(0), members: vec![1], ..fleet() }));
    assert!(!identity_valid(&SearchIdentity { members: vec![0, 0], ..fleet() }));
}
