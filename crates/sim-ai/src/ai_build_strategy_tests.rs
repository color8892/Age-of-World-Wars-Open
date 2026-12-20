use super::{BuildStrategy, BuildingKind, Project, ReservedSlots, select_project};
use BuildingKind::{CivilFactory, Dockyard, Infrastructure, LandFort, MilitaryFactory};

fn project(kind: BuildingKind, state: u32) -> Project {
    Project { kind, state, ..Default::default() }
}

#[test]
fn reservations_match_full_scan_across_countries_and_inherited_projects() {
    let queues: Vec<Vec<_>> = (0..128)
        .map(|country| {
            (0..37)
                .map(|i| Project {
                    kind: [CivilFactory, LandFort, Infrastructure, MilitaryFactory, Dockyard][(country + i) % 5],
                    repair: i % 7 == 0,
                    state: u32::try_from((country * 13 + i) % 67).unwrap(),
                    ..Default::default()
                })
                .collect()
        })
        .collect();
    let index = ReservedSlots::new(64, &queues);
    for owner in [0, 1, 63, 127] {
        for inherited in [None, Some(project(CivilFactory, 3)), Some(project(LandFort, 9))] {
            let mut local = queues[owner].clone();
            if let Some(p) = inherited {
                local.insert(0, p);
            }
            for state in 0..64 {
                let expected = local
                    .iter()
                    .chain(queues.iter().enumerate().filter(|(i, _)| *i != owner).flat_map(|(_, q)| q))
                    .filter(|p| p.state == state && p.kind.takes_slot() && !p.repair)
                    .count();
                let slot = inherited.filter(|p| p.kind.takes_slot()).map(|p| p.state);
                assert_eq!(index.used(state, slot), i32::try_from(expected).unwrap());
            }
        }
    }
}

#[test]
fn unmet_placeable_targets_precede_weighted_builds() {
    let strategy = BuildStrategy {
        targets: vec![(LandFort, 5), (CivilFactory, 2), (Dockyard, 1), (MilitaryFactory, 3)],
        builds: vec![(CivilFactory, None, 100)],
    };
    let picked = select_project(
        2,
        7,
        0,
        &[],
        &strategy,
        |k| {
            assert_ne!(k, LandFort);
            if k == CivilFactory { 2 } else { 0 }
        },
        |k, _| {
            assert_ne!(k, CivilFactory);
            (k != Dockyard).then(|| project(k, 1))
        },
        |_| None,
    );
    assert_eq!(picked, Some(project(MilitaryFactory, 1)));
}

#[test]
fn weighted_choices_keep_the_original_order_and_factory_fallback() {
    let strategy = BuildStrategy { builds: vec![(CivilFactory, None, 2), (Dockyard, None, 3)], targets: vec![] };
    let choose = |salt| select_project(0, 0, salt, &[], &strategy, |_| 0, |k, _| Some(project(k, 0)), |_| None).map(|p| p.kind);
    // Weights 2 and 3 in their listed order, then the factory rule's 1, over one draw of the shared stream.
    let mut seen = [false; 3];
    for salt in 0..64 {
        let pick = aoww_types::rng::below(aoww_types::rng::Stream::AiBuildStrategy, &[0, 0, salt], 6);
        let (bucket, expected) = match pick {
            0..2 => (0, Some(CivilFactory)),
            2..5 => (1, Some(Dockyard)),
            _ => (2, None),
        };
        assert_eq!(choose(salt), expected, "salt {salt} drew {pick}");
        seen[bucket] = true;
    }
    assert_eq!(seen, [true; 3], "64 salts reach every option");
}

#[test]
fn state_ids_and_province_ids_suppress_only_matching_orders() {
    let queue = [project(CivilFactory, 1), Project { province: 19, ..project(LandFort, 1) }];
    let strategy = BuildStrategy {
        builds: vec![(CivilFactory, Some(99), 1), (LandFort, Some(19), 1), (CivilFactory, None, 1), (LandFort, None, 1)],
        targets: vec![],
    };
    let result = select_project(
        0,
        0,
        0,
        &queue,
        &strategy,
        |_| 0,
        |_, _| panic!("queued order reached placement"),
        |state| {
            assert_eq!(state, 1);
            Some(99)
        },
    );
    assert_eq!(result, None);
}

#[test]
fn repairs_do_not_block_builds_and_nonpositive_weights_are_skipped() {
    let queue = [Project { repair: true, ..project(CivilFactory, 1) }];
    let strategy = BuildStrategy {
        builds: vec![(MilitaryFactory, None, 0), (Dockyard, None, -2), (CivilFactory, Some(99), 5), (CivilFactory, None, 5)],
        targets: vec![],
    };
    let result = select_project(
        0,
        0,
        0,
        &queue,
        &strategy,
        |_| 0,
        |kind, target| {
            assert_eq!((kind, target), (CivilFactory, Some(99)));
            Some(project(kind, 1))
        },
        |_| Some(99),
    );
    assert_eq!(result, Some(project(CivilFactory, 1)));
}
