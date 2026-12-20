use aoww_core::testkit::scenarios::completed_focus;

#[test]
#[cfg_attr(
    any(not(feature = "real-data-tests"), not(feature = "slow-tests")),
    ignore = "long real-data simulation; run with --features real-data-tests,slow-tests (final acceptance)"
)]
fn historical_germany_reaches_anschluss() {
    let _profile = aoww_core::testkit::profile_test("focus::historical_plan_tests::historical_germany_reaches_anschluss");
    let Some((mut world, data)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::Historical) else { return };
    let ger = data.tag("GER").unwrap();
    aoww_core::sim::world_decisions::fire_on_action(&mut world, "on_startup", 0, aoww_core::sim::NONE);
    // Up to 900 days; the historical plan usually reaches the focus sooner, so stop there.
    for _ in 0..900 {
        aoww_core::sim::world_day::step_day(&mut world);
        if completed_focus(&world, ger, "GER_anschluss") {
            break;
        }
    }
    let tree = world.st.focus_tree[ger as usize].unwrap();
    let focuses = &world.st.focus.trees[tree].focuses;
    let done: Vec<_> = focuses.iter().enumerate().filter(|(i, _)| world.focus.done[ger as usize][*i]).map(|(_, f)| f.id.as_str()).collect();
    let anschluss = focuses.iter().position(|f| f.id == "GER_anschluss").unwrap();
    assert!(
        completed_focus(&world, ger, "GER_anschluss"),
        "done={done:?}, current={:?}, available={}, trigger={:?}",
        world.focus.current[ger as usize],
        aoww_core::sim::world_technology::focus_available(&world, aoww_core::sim::CountryId(ger), anschluss as u16),
        focuses[anschluss].available.as_ref().map(|s| aoww_core::script::conditions::trigger(&world, s, ger))
    );
}
