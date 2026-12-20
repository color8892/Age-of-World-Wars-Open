use aoww_core::sim::WarMode;
use aoww_core::sim::test_runtime::OccupationRefreshError;
use aoww_core::sim::test_runtime::RefreshGuard;
use std::sync::Arc;

#[test]
fn occupation_refresh_guard_rejects_same_manager_and_recovers_after_unwind_without_rollback() {
    let data = crate::testkit::grid_data(9, 3, &["AAA", "BBB", "CCC"], 0, 20);
    let mut world = crate::sim::new_world(Arc::new(crate::testkit::grid_map(9, 3, 0)), &data, WarMode::None, 1.0);
    let other = world.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = RefreshGuard::enter(&world, 0).unwrap();
        assert!(matches!(RefreshGuard::enter(&world, 0), Err(OccupationRefreshError::Reentrant { occupier: 0 })));
        let _other_country = RefreshGuard::enter(&world, 1).unwrap();
        let _other_world = RefreshGuard::enter(&other, 0).unwrap();
        world.script_vars.flags[0].insert("committed_before_unwind".into());
        panic!("interrupted occupation callback");
    }));
    assert!(result.is_err());
    assert!(world.script_vars.flags[0].contains("committed_before_unwind"));
    let _recovered = RefreshGuard::enter(&world, 0).unwrap();
}
