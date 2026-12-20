use aoww_sim_politics::elections::{initial_election_anchor, next_election_day};
use aoww_world::{date_of, day_of as day};

#[test]
fn election_anchor_advances_pre_campaign_dates_by_whole_cadences() {
    // FRA: 1932.5.1 with a 48-month cadence anchors at its 1936.5.1 term.
    assert_eq!(initial_election_anchor(Some((1932, 5, 1)), 48), Some(day((1936, 5, 1))));
    // LIT: 1926.5.8 with 120 months reaches 1936.5.8 in one step; the raw
    // 1936.5.8 twin of the clamped day_of must not shortcut the cadence.
    assert_eq!(initial_election_anchor(Some((1926, 5, 8)), 120), Some(day((1936, 5, 8))));
    // LAT: 1931.10.3 with 10-month terms walks six cadences to 1936.10.3.
    assert_eq!(initial_election_anchor(Some((1931, 10, 3)), 10), Some(day((1936, 10, 3))));
    // MEX: 1934.7.1 with 72 months anchors at the 1940.7.1 term (mexico.18).
    assert_eq!(initial_election_anchor(Some((1934, 7, 1)), 72), Some(day((1940, 7, 1))));
    // Anchors already inside the campaign pass through untouched.
    assert_eq!(initial_election_anchor(Some((1936, 2, 16)), 48), Some(day((1936, 2, 16))));
    assert_eq!(initial_election_anchor(Some((1939, 2, 8)), 60), Some(day((1939, 2, 8))));
    // No cadence, or no anchor at all: nothing to schedule.
    assert_eq!(initial_election_anchor(Some((1932, 5, 1)), 0), None);
    assert_eq!(initial_election_anchor(None, 48), None);
}

#[test]
fn election_terms_follow_the_calendar_cadence_after_the_anchor() {
    // USA: 1932.11.8 with a 48-month cadence anchors at the 1936.11.8 term,
    // whose first in-campaign successor is the 1940.11.8 election.
    let usa = initial_election_anchor(Some((1932, 11, 8)), 48).unwrap();
    assert_eq!(date_of(usa), (1936, 11, 8));
    assert_eq!(date_of(next_election_day(usa, 48, 0)), (1940, 11, 8));
    // A save that has passed a term advances the anchor without refiring it:
    // strictly after the current day, so a due date itself still counts as missed.
    assert_eq!(date_of(next_election_day(usa, 48, next_election_day(usa, 48, 0))), (1944, 11, 8));
    assert_eq!(date_of(next_election_day(usa, 48, next_election_day(usa, 48, 0) - 1)), (1940, 11, 8));
    // A zero cadence never schedules (TUR's 1936 book allows elections without a frequency).
    assert_eq!(next_election_day(usa, 0, 0), u32::MAX);
    // Month-end clamps follow the pact calendar (1936.1.31 + 1 month = 1936.2.28).
    let jan31 = initial_election_anchor(Some((1936, 1, 31)), 1).unwrap();
    assert_eq!(date_of(next_election_day(jan31, 1, jan31)), (1936, 2, 28));
}
