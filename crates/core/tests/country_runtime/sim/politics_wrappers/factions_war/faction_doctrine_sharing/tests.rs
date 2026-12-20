use aoww_sim_politics::faction_doctrine_sharing::sharing_grant;

#[test]
fn sharing_budget_caps_highest_donor_gap_without_banking_or_duplicate_donors() {
    assert_eq!(sharing_grant(20_000, 70_000, 100_000, 14_000), 14_000);
    assert_eq!(sharing_grant(60_000, 70_000, 100_000, 14_000), 10_000);
    assert_eq!(sharing_grant(99_000, 200_000, 100_000, 14_000), 1_000);
    assert_eq!(sharing_grant(70_000, 60_000, 100_000, 14_000), 0);
}
