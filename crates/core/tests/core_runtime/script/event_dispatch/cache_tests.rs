use aoww_core::script::event_dispatch::{periodic_on_actions_cache_snapshot, random_events_cache_snapshot};
use aoww_core::testkit::cache_mode::{with_caches, without_caches};

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn event_dispatch_caches_match_a_fresh_build() {
    let Some((w, _)) = aoww_core::testkit::real_world(aoww_core::sim::WarMode::None) else { return };
    let fresh_periodic = without_caches(|| periodic_on_actions_cache_snapshot(&w.st));
    let fresh_random = without_caches(|| random_events_cache_snapshot(&w.st));
    for _ in 0..2 {
        let cached = with_caches(|| periodic_on_actions_cache_snapshot(&w.st));
        assert_eq!(
            (cached.has_daily, cached.has_weekly, cached.has_monthly),
            (fresh_periodic.has_daily, fresh_periodic.has_weekly, fresh_periodic.has_monthly)
        );
        assert_eq!(
            (cached.has_any_daily_tag, cached.has_any_weekly_tag, cached.has_any_monthly_tag),
            (fresh_periodic.has_any_daily_tag, fresh_periodic.has_any_weekly_tag, fresh_periodic.has_any_monthly_tag)
        );
        assert_eq!(cached.country_tags, fresh_periodic.country_tags);
        let random = with_caches(|| random_events_cache_snapshot(&w.st));
        assert_eq!(random.untagged, fresh_random.untagged);
        assert_eq!(random.by_country, fresh_random.by_country);
    }
}
