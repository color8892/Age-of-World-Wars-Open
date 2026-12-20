use super::*;

fn select(
    controller: u16,
    owner: u16,
    order: Option<&[u16]>,
    membership: &[u16],
    owning: &[u16],
    accepted: &[u16],
) -> Result<Option<u16>, String> {
    select_initial_identity(controller, owner, order, membership, Some, |c| Some(owning.contains(&c)), |_, c| Ok(accepted.contains(&c)))
}

#[test]
fn current_legal_owner_precedes_core_order_only_when_owning_and_core() {
    assert_eq!(select(0, 2, Some(&[1, 2]), &[1, 2], &[1, 2], &[1, 2]), Ok(Some(2)));
    assert_eq!(select(0, 2, None, &[1, 2], &[1, 2], &[1, 2]), Ok(Some(2)));
    assert_eq!(select(0, 2, Some(&[1, 2]), &[1, 2], &[1], &[1, 2]), Ok(Some(1)));
    assert_eq!(select(0, 3, Some(&[1, 2]), &[1, 2], &[1, 3], &[1, 3]), Ok(Some(1)));
    assert_eq!(select(0, 2, Some(&[1, 2]), &[1, 2], &[1, 2], &[1]), Ok(Some(1)));
}

#[test]
fn owned_tier_precedes_landless_and_each_tier_preserves_known_order() {
    assert_eq!(select(0, NONE, Some(&[1, 3, 2]), &[1, 2, 3], &[2, 3], &[1, 2, 3]), Ok(Some(3)));
    assert_eq!(select(0, NONE, Some(&[1, 2, 3]), &[1, 2, 3], &[2, 3], &[1, 2, 3]), Ok(Some(2)));
    assert_eq!(select(0, NONE, Some(&[3, 1, 2]), &[1, 2, 3], &[], &[1, 2, 3]), Ok(Some(3)));
    assert_eq!(select(0, NONE, Some(&[3, 1, 2]), &[1, 2, 3], &[2], &[1, 3]), Ok(Some(3)));
}

#[test]
fn self_is_only_fallback_even_against_landless_candidates() {
    assert_eq!(select(0, 0, Some(&[0, 1]), &[0, 1], &[0], &[0, 1]), Ok(Some(1)));
    assert_eq!(select(0, 0, None, &[0, 1], &[0], &[0, 1]), Ok(Some(1)));
    assert_eq!(select(0, 0, Some(&[0, 1]), &[0, 1], &[0], &[0]), Ok(Some(0)));
    assert_eq!(select(0, 0, None, &[0, 1], &[0], &[0]), Ok(Some(0)));
    assert_eq!(select(0, NONE, Some(&[1]), &[1], &[], &[]), Ok(Some(NONE)));
}

#[test]
fn normalization_is_one_step_and_ownership_uses_normalized_country() {
    // 7 is a landed child of landless2; original_tag(2)=3 must not be followed.
    let original = |c| {
        Some(match c {
            7 => 2,
            2 => 3,
            _ => c,
        })
    };
    assert_eq!(
        select_initial_identity(0, NONE, Some(&[7, 1]), &[1, 7], original, |c| Some([1, 7].contains(&c)), |_, _| Ok(true)),
        Ok(Some(1))
    );
    // Owner7 normalizes2, but raw membership[1,7] contains no2: no owner priority.
    assert_eq!(select_initial_identity(0, 7, Some(&[1, 7]), &[1, 7], original, |_| Some(true), |_, _| Ok(true)), Ok(Some(1)));
    // Physical child controller7 is distinct from its original2.
    assert_eq!(
        select_initial_identity(
            7,
            NONE,
            Some(&[7]),
            &[7],
            original,
            |_| Some(false),
            |controller, candidate| {
                assert_eq!((controller, candidate), (7, 2));
                Ok(true)
            }
        ),
        Ok(Some(2))
    );
}

#[test]
fn empty_cores_returns_raw_controller_not_initializer_normalization() {
    assert_eq!(
        select_initial_identity(
            7,
            NONE,
            None,
            &[],
            |c| {
                assert_eq!(c, 7);
                Some(2)
            },
            |_| panic!("empty branch does not need ownership"),
            |controller, candidate| {
                assert_eq!((controller, candidate), (7, 2));
                Ok(true)
            }
        ),
        Ok(Some(7))
    );
    assert_eq!(select(7, NONE, None, &[], &[], &[]), Ok(Some(NONE)));
    // Nonempty all-failed cores must not take the empty-core controller branch.
    assert_eq!(select(0, NONE, Some(&[1]), &[1], &[], &[0]), Ok(Some(NONE)));
}

#[test]
fn unknown_order_resolves_only_permutation_invariant_winner() {
    assert_eq!(select(0, NONE, None, &[1, 2], &[1, 2], &[1, 2]), Ok(None));
    assert_eq!(select(0, NONE, None, &[1, 2], &[], &[1, 2]), Ok(None));
    assert_eq!(select(0, NONE, None, &[1, 2], &[2], &[1, 2]), Ok(Some(2)));
    assert_eq!(select(0, NONE, None, &[1, 2], &[1, 2], &[2]), Ok(Some(2)));
    assert_eq!(select(0, NONE, None, &[1, 2], &[], &[]), Ok(Some(NONE)));
    // Two raw cores normalize to one candidate, so no ordering ambiguity.
    assert_eq!(select_initial_identity(0, NONE, None, &[7, 8], |_| Some(2), |_| Some(false), |_, _| Ok(true)), Ok(Some(2)));
}

#[test]
fn unique_unordered_result_agrees_with_every_three_core_permutation() {
    let permutations = [[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]];
    for owned_mask in 0..8 {
        let owning: Vec<_> = (1..=3).filter(|c| owned_mask & (1 << (c - 1)) != 0).collect();
        for accepted_mask in 0..8 {
            let accepted: Vec<_> = (1..=3).filter(|c| accepted_mask & (1 << (c - 1)) != 0).collect();
            let outcomes: Vec<_> =
                permutations.iter().map(|order| select(0, NONE, Some(order), &[1, 2, 3], &owning, &accepted).unwrap().unwrap()).collect();
            let expected = outcomes.iter().all(|c| *c == outcomes[0]).then_some(outcomes[0]);
            assert_eq!(select(0, NONE, None, &[1, 2, 3], &owning, &accepted), Ok(expected));
        }
    }
}

#[test]
fn unresolved_inputs_and_eligibility_errors_are_not_false() {
    assert_eq!(select_initial_identity(0, NONE, Some(&[1]), &[1], |_| None, |_| Some(true), |_, _| Ok(true)), Ok(None));
    assert_eq!(select_initial_identity(0, NONE, Some(&[1]), &[1], Some, |_| None, |_, _| Ok(true)), Ok(None));
    assert_eq!(
        select_initial_identity(0, 1, None, &[1], Some, |_| Some(true), |_, _| Err("unresolved owner gate".into())),
        Err("unresolved owner gate".into())
    );
    assert_eq!(
        select_initial_identity(0, NONE, None, &[], Some, |_| Some(false), |_, _| Err("unresolved empty gate".into())),
        Err("unresolved empty gate".into())
    );
    assert_eq!(select_initial_identity(0, NONE, None, &[1], |_| Some(NONE), |_| Some(false), |_, _| Ok(true)), Ok(None));
    // A known first winner does not evaluate lower-priority unknown gates.
    assert_eq!(
        select_initial_identity(
            0,
            NONE,
            Some(&[1, 2]),
            &[1, 2],
            Some,
            |_| Some(true),
            |_, c| if c == 1 { Ok(true) } else { Err("must not evaluate".into()) }
        ),
        Ok(Some(1))
    );
}

#[test]
fn contradictory_order_and_membership_are_rejected() {
    for (order, membership) in [
        (Some(&[1, 1][..]), &[1, 2][..]),
        (Some(&[1][..]), &[1, 2][..]),
        (Some(&[1, 3][..]), &[1, 2][..]),
        (None, &[2, 1][..]),
        (None, &[1, 1][..]),
        (None, &[NONE][..]),
    ] {
        assert!(select(0, NONE, order, membership, &[], &[]).is_err());
    }
}
