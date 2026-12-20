use super::{
    BuildingKind, CONVERT_PROVINCE, CommandError, Construction, Project, Training, checked_run, conversion_count, fresh_entry, selection,
    transfer_project,
};

#[test]
fn selection_rejects_empty_mixed_and_out_of_range_groups() {
    let mut q = vec![Training::default(); 3];
    q[1].priority = 1;
    assert_eq!(selection(&q, 0, 2), Some(0..2));
    assert_eq!(selection(&q, 0, 0), None);
    assert_eq!(selection(&q, 2, 2), None);
    assert_eq!(selection(&q, 1, usize::MAX), None);
    q[2].colonial_from = Some(4);
    assert_eq!(selection(&q, 1, 2), None);
    q[1].template_id = 2;
    assert_eq!(selection(&q, 0, 2), None);
}

#[test]
fn resize_requires_an_exact_run_boundary() {
    let mut q = vec![Training::default(); 3];
    q[1].days_left = 7;
    q[2].veteran_manpower = true;
    assert_eq!(checked_run(&q, 0, 2), Ok(2));
    assert!(matches!(checked_run(&q, 1, 1), Err(CommandError::Invalid(_))));
    assert!(matches!(checked_run(&q, 0, 3), Err(CommandError::Stale(_))));
    assert!(matches!(checked_run(&q, 3, 1), Err(CommandError::NotFound(_))));
}

#[test]
fn extending_a_run_does_not_duplicate_paid_resources() {
    let mut last = Training {
        template_id: 2,
        priority: 1,
        deploy_state: 9,
        veteran_manpower: true,
        colonial_from: Some(4),
        started: true,
        subject_manpower: 10,
        ..Default::default()
    };
    last.equipment[0] = 7;
    last.named_equipment.0.insert(8, 7);
    let added = fresh_entry(&last, 60);
    assert!(added.same_run(&last));
    assert_eq!((added.days_left, added.started, added.subject_manpower), (60, false, 0));
    assert_eq!(added.equipment, Training::default().equipment);
    assert_eq!(added.named_equipment, Training::default().named_equipment);
}

#[test]
fn conversion_reserves_only_matching_factories() {
    let p = Project { state: 1, province: CONVERT_PROVINCE, kind: BuildingKind::MilitaryFactory, ..Default::default() };
    let q = [p, Project { state: 2, ..p }, Project { province: 0, ..p }];
    assert_eq!(conversion_count(&q, 1, true, 3, 5), 2);
    assert_eq!(conversion_count(&q, 1, false, 3, 5), 3);
    assert_eq!(conversion_count(&q, 1, true, 1, 2), 0);
}

#[test]
fn manual_takeover_preserves_progress_once() {
    let mut con = Construction { target: Some((4, BuildingKind::CivilFactory)), progress: 75, last_war: Some(9) };
    let p = transfer_project(&mut con).unwrap();
    assert_eq!((p.state, p.kind, p.progress), (4, BuildingKind::CivilFactory, 75));
    assert_eq!((con.progress, con.last_war), (0, Some(9)));
    assert_eq!(transfer_project(&mut con), None);
}
