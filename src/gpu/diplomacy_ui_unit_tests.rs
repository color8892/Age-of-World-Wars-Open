use super::*;
#[test]
fn v160_missile_ll_gui_once_and_daily_preserve_exact_model_and_frequency() {
    assert!(matches!(
        click("dipl_missile_once_31"),
        Some(Action::MissileLendLease { model: 31, amount: 1, monthly: false, percent: false, daily: false })
    ));
    assert!(matches!(
        click("dipl_missile_daily_31"),
        Some(Action::MissileLendLease { model: 31, amount: 100, monthly: true, percent: true, daily: true })
    ));
}
#[test]
fn v160_missile_ll_gui_rejects_anonymous_malformed_and_information_rows() {
    for button in [
        "dipl_missile_once_0",
        "dipl_missile_daily_0",
        "dipl_missile_once_x",
        "dipl_missile_daily_31_extra",
        "dipl_missile_info_31",
        "dipl_missile_block_31",
    ] {
        assert!(click(button).is_none());
    }
}
#[test]
fn pact_gui_checks_current_rules_and_queued_commands_recheck() {
    let map = std::sync::Arc::new(crate::testkit::grid_map(6, 3, 0));
    let data = crate::testkit::grid_data(6, 3, &["AAA", "BBB"], 0, 20);
    let mut world = crate::sim::new_world(map, &data, crate::sim::WarMode::None, 1.0);
    assert!(matches!(click("dipl_break_non_aggression"), Some(Action::BreakNonAggression)));
    assert!(matches!(
        nap_command(aoww_core::sim::non_aggression::can_break_non_aggression(&world, 0, 1), 0, 1),
        Err(crate::sim::NapBreakRefusal::NoPact)
    ));
    assert!(aoww_core::sim::non_aggression::sign_non_aggression(&mut world, 0, 1));
    assert!(matches!(
        nap_command(aoww_core::sim::non_aggression::can_break_non_aggression(&world, 0, 1), 0, 1),
        Err(crate::sim::NapBreakRefusal::Unbreakable { .. })
    ));
    world.divisions.clear();
    let signed = world.day;
    world.day = aoww_core::sim::non_aggression::add_months(signed, 24);
    let command = nap_command(aoww_core::sim::non_aggression::can_break_non_aggression(&world, 0, 1), 0, 1).unwrap();
    world.day = signed;
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, std::slice::from_ref(&command));
    assert!(aoww_core::diplomacy::non_aggression_until(&world, 0, 1).is_some(), "stale GUI permission cannot cancel a protected pact");
    world.day = aoww_core::sim::non_aggression::add_months(signed, 24);
    let _ = aoww_core::sim::world_commands::apply_commands(&mut world, &[command]);
    assert!(aoww_core::diplomacy::non_aggression_until(&world, 0, 1).is_none());
}
