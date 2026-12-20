use super::*;

#[test]
fn background_and_explicit_worker_counts_obey_the_same_limit() {
    for value in [None, Some(""), Some("0"), Some("invalid"), Some("24")] {
        assert_eq!(background_workers(24, value, None), 8);
    }
    assert_eq!(background_workers(3, None, None), 3);
    assert_eq!(background_workers(24, Some("2"), Some(8)), 2);
    assert_eq!(background_workers(24, Some("8"), Some(1)), 1);
    assert_eq!(background_workers(24, Some("24"), Some(4)), 4);
    assert!(pool(0).is_err());
    assert!(pool(9).is_err());
    for n in [1, 8] {
        assert_eq!(pool(n).unwrap().install(rayon::current_num_threads), n);
    }
}
