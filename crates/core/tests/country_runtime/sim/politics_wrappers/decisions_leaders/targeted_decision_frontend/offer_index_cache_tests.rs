use aoww_core::sim::test_runtime::targeted_offer_index;
use aoww_core::testkit::cache_mode::with_caches;
use aoww_core::testkit::cache_mode::without_caches;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn offer_index_cache_matches_a_fresh_build() {
    let Some((w, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let fresh = without_caches(|| targeted_offer_index(&w.st));
    for _ in 0..2 {
        let cached = with_caches(|| targeted_offer_index(&w.st));
        assert_eq!(cached.canonical_all_len(), fresh.canonical_all_len());
        assert_eq!(cached.canonical_ai_len(), fresh.canonical_ai_len());
        assert_eq!(cached.ai_targets_len(), fresh.ai_targets_len());
        assert_eq!(cached.ai_weight_plans_len(), fresh.ai_weight_plans_len());
        assert_eq!(cached.all_states_len(), fresh.all_states_len());
        assert_eq!(cached.n_categories(), fresh.n_categories());
    }
    assert!(fresh.canonical_all_len() > 0, "the fixture has targeted decisions to compare");
}
