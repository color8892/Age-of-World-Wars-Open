use aoww_core::sim::test_runtime::targeted_category_allowed_at_ro;
use aoww_core::sim::test_runtime::targeted_record_allowed_at_ro;
use aoww_core::testkit::cache_mode::with_caches;
use aoww_core::testkit::cache_mode::without_caches;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn allowed_gate_cache_matches_a_fresh_evaluation() {
    let Some((w, _)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let categories = w.st.decision_data.categories.len();
    let records = w.st.targeted_decisions.records.len();
    for actor in (0..w.alive.len() as u16).step_by(11) {
        for cat in 0..categories {
            let fresh = without_caches(|| targeted_category_allowed_at_ro(&w, actor, cat));
            for _ in 0..2 {
                assert_eq!(with_caches(|| targeted_category_allowed_at_ro(&w, actor, cat)), fresh, "actor {actor} category {cat}");
            }
        }
        for rec in 0..records {
            let fresh = without_caches(|| targeted_record_allowed_at_ro(&w, actor, rec));
            for _ in 0..2 {
                assert_eq!(with_caches(|| targeted_record_allowed_at_ro(&w, actor, rec)), fresh, "actor {actor} record {rec}");
            }
        }
    }
}
