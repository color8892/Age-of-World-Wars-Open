use super::*;

#[test]
fn law_eligibility_and_current_country_are_independent() {
    let snap = Snapshot {
        laws: vec![("group".into(), vec![("old".into(), 0, false), ("new".into(), 10, true)])],
        ideas: vec![vec!["old".into()], vec!["new".into()]],
        ..Default::default()
    };
    assert_eq!(law_selection(&snap, 0, "old"), (false, true));
    assert_eq!(law_selection(&snap, 0, "new"), (true, false));
    assert_eq!(law_selection(&snap, 1, "new"), (true, true));
    assert_eq!(law_selection(&snap, 1, "missing"), (false, false));
}

#[test]
fn advisor_requires_the_right_role_pair_and_seat() {
    let snap = Snapshot {
        advisor_slots: vec![("chief".into(), vec![], vec![(3, 1)]), ("political_advisor".into(), vec![], vec![(3, 2), (4, 1)])],
        ..Default::default()
    };
    assert_eq!(political_advisor_candidate_count(&snap), 2);
    assert!(advisor_offered(&snap, 3, 2, 0));
    assert!(!advisor_offered(&snap, 3, 1, 0));
    assert!(!advisor_offered(&snap, 3, 2, u32::MAX));
}

#[test]
fn diplomacy_ranks_wars_allies_claims_and_majors_before_other_countries() {
    use aoww_world::types::diplo;
    let snap = crate::view::Snapshot {
        diplo: vec![0, 0, 0, diplo::JUSTIFYING, diplo::ALLY, diplo::WAR | diplo::ALLY, diplo::WAR],
        factories: vec![(1, 0), (1, 0), (1, 0), (1, 0), (1, 0), (1, 0), (0, 0)],
        ..Default::default()
    };
    assert_eq!(super::diplomacy_list_order(&snap, 0, &[false, false, true]), [5, 4, 3, 2, 1]);
}
