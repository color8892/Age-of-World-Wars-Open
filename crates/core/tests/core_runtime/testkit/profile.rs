use aoww_core::testkit::*;
#[test]
fn rayon_profile_context_is_restored_after_success_and_panic() {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
    let profile = TestProfile::enabled_for_test("profile-context-control");
    profile_pool_install(&pool, || {
        let _phase = profile_phase("worker");
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        profile_pool_install(&pool, || {
            let _phase = profile_phase("worker-panic");
            panic!("controlled profiling unwind");
        });
    }));
    assert!(result.is_err());
    pool.install(|| assert!(!profile_active()));
    let data = profile.stage_calls();
    assert_eq!(data["worker"], 1);
    assert_eq!(data["worker-panic"], 1);
    assert_eq!(data.len(), 2);
}
