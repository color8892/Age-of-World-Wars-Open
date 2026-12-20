use super::{daily_reinforcement, reinforcement_cost, role_group};

#[test]
fn partial_deliveries_never_exceed_the_missing_strength() {
    assert_eq!(daily_reinforcement(8, 1000), 8);
    assert_eq!(daily_reinforcement(90, 500), 15);
    assert_eq!(daily_reinforcement(90, 0), 0);
}

#[test]
fn successive_reinforcements_pay_the_same_rounding_as_one_delivery() {
    for cost in [1, 37, 999, 13001] {
        let paid: i64 = (0..1000).map(|strength| reinforcement_cost(strength, cost, 1)).sum();
        assert_eq!(paid, cost);
    }
}

#[test]
fn compatible_roles_share_budget_slots() {
    assert_eq!(role_group("armor"), role_group("heavy_armor"));
    assert_ne!(role_group("garrison"), role_group("infantry"));
    assert_eq!(role_group("unknown_role"), None);
}
