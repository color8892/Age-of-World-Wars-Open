mod deadline_shortcut_tests;
mod hour_batch_fixture_tests;
mod registry_tests;

fn observe_hours(w: &mut aoww_core::sim::World) {
    aoww_core::sim::test_runtime::observe_hours(w, |w, clock, end, next, hourly_work, naval, landing, ability| {
        assert_eq!(next, deadline_shortcut_tests::old_next(w, clock, end, hourly_work));
        deadline_shortcut_tests::observe(hourly_work, clock, next);
        hour_batch_fixture_tests::observe(w, clock, next, naval, landing, ability);
    });
}
