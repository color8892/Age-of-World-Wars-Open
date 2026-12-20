use super::{CountryId, StateRecruitment, StateRecruitmentReport, advance_budget, fielded_counts};

#[test]
fn single_pass_counts_match_per_country_scan() {
    for size in [0, 1, 32, 4096] {
        let owners: Vec<_> = (0..size).map(|i| if i % 17 == 0 { CountryId::NONE } else { CountryId((i * 7) % 15) }).collect();
        let expected: Vec<_> = (0..12).map(|c| owners.iter().filter(|&&owner| owner == CountryId(c)).count()).collect();
        assert_eq!(fielded_counts(12, owners.into_iter()), expected);
    }
}

#[test]
fn future_clock_is_rejected_even_during_initialization() {
    let mut book = StateRecruitment { mobilization_day: Some(8), ..Default::default() };
    let before = book.clone();
    for historical in [false, true] {
        assert_eq!(
            advance_budget(&mut book, 7, CountryId(1), historical, None, 0.0, 1).unwrap_err(),
            "mobilization clock is ahead of world"
        );
        assert_eq!(book, before);
    }
}

#[test]
fn daily_credit_uses_previous_rate_and_target_once() {
    let mut book = StateRecruitment {
        mobilization_day: Some(2),
        mobilization_holder: 1,
        pending_target_micro: 20,
        rate_micro_per_day: 2.25,
        budget_fraction: 0.25,
        ..Default::default()
    };
    let report = StateRecruitmentReport {
        target_micro: 80,
        mobilized_micro: 3,
        own_mobilized_micro: 3,
        daily_rate_micro: 100,
        daily_rate_submicro_billionths: 0,
        daily_budget_micro: 0,
        daily_spent_micro: 0,
        local_non_core_millionths: 0,
        non_core_access_millionths: 0,
    };
    let mut capped = book.clone();
    capped.pending_target_micro = 4;
    advance_budget(&mut capped, 4, CountryId(1), false, Some(&report), 100.0, 1).unwrap();
    assert_eq!((capped.budget_micro, capped.budget_fraction), (1, 0.0));
    assert!(advance_budget(&mut capped, 4, CountryId(1), false, Some(&report), f64::NAN, 1).is_err());
    advance_budget(&mut book, 4, CountryId(1), false, Some(&report), 100.0, 1).unwrap();
    assert_eq!((book.budget_micro, book.budget_fraction), (4, 0.75));
    assert_eq!((book.eligible_target_micro, book.pending_target_micro), (20, 80));
    let before = book.clone();
    advance_budget(&mut book, 4, CountryId(1), false, Some(&report), 100.0, 1).unwrap();
    assert_eq!(book, before);
}

#[test]
fn recapture_cannot_restore_the_unspent_budget() {
    let mut book = StateRecruitment {
        mobilization_day: Some(1),
        mobilization_holder: 1,
        spent_micro: 5,
        budget_micro: 12,
        budget_fraction: 0.5,
        eligible_target_micro: 40,
        ..Default::default()
    };
    book.claims.insert(1, 5);
    for holder in [2, 1] {
        advance_budget(&mut book, 1, CountryId(holder), false, None, 0.0, 1).unwrap();
        assert_eq!((book.spent_micro, book.budget_micro), (5, 5));
        assert_eq!((book.budget_fraction, book.eligible_target_micro), (0.0, 0));
        assert_eq!(book.claims.get(&1), Some(&5));
    }
}
