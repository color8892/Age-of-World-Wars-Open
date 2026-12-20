use crate::sim::WarMode;
pub use aoww_core::testkit::*;
use std::sync::Arc;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn cached_world_copies_keep_dynamic_and_static_edits_local() {
    let (mut first, data) = real_world(WarMode::None).unwrap();
    let (second, _) = real_world(WarMode::None).unwrap();
    let original = crate::sim::world_day::checksum(&second);
    assert_eq!(crate::sim::world_day::checksum(&first), original);
    assert!(!Arc::ptr_eq(&first.st, &second.st), "each caller owns its Static wrapper");
    let before = second.st.defines.ai_attack_min_ratio;
    let st = Arc::get_mut(&mut first.st).expect("a test can still edit its own static wrapper");
    Arc::make_mut(&mut st.defines).ai_attack_min_ratio = before + 1;
    first.controller[1] = aoww_types::CountryId(crate::sim::NONE);
    first.day = 7;
    assert_eq!(second.day, 0);
    assert_eq!(crate::sim::world_day::checksum(&second), original);
    assert_eq!(second.st.defines.ai_attack_min_ratio, before);
    let (third, _) = real_world(WarMode::None).unwrap();
    assert_eq!(crate::sim::world_day::checksum(&third), original, "neither edit changed the cached seed");
    let direct = crate::sim::new_world(second.st.map.clone(), data, WarMode::None, 1.0);
    assert_eq!(crate::sim::world_day::checksum(&third), crate::sim::world_day::checksum(&direct), "cached and direct starts agree");
}

#[test]
fn malformed_installed_data_is_a_failure_even_in_the_synthetic_suite() {
    let path = std::env::temp_dir().join(format!("aoww-bad-install-{}", std::process::id()));
    std::fs::create_dir_all(path.join("map")).unwrap();
    std::fs::write(path.join("map/definition.csv"), "invalid definition").unwrap();
    let result = std::panic::catch_unwind(|| load_real_data(&path));
    std::fs::remove_dir_all(path).unwrap();
    assert!(result.is_err(), "present but malformed data must not turn into None");
}

mod profile {
    use super::per_thread_count;
    #[test]
    fn per_thread_count_returns_results_in_order_and_propagates_panics() {
        assert_eq!(per_thread_count([1, 8], |threads| threads * 10), [10, 80]);
        let panicked = std::panic::catch_unwind(|| per_thread_count([1, 2], |threads| assert_ne!(threads, 2, "boom")));
        assert!(panicked.is_err(), "a failing run fails the caller");
    }
}
