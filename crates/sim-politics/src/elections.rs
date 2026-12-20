//! Election calendar, script settings and daily term changes.
use crate::PoliticsHost;
use crate::world_view::split_country_books;
use aoww_types::CountryId;
use aoww_world::{World, state::elections::ElectionState};

/// Checked date math on the engine's 365-day calendar, including month-end clamps.
fn election_calendar_day((y, m, d): (u32, u32, u32)) -> Option<u32> {
    const DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if y < 1936 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let days = u64::from(y - 1936) * 365
        + u64::from(DAYS.get(..m as usize - 1)?.iter().sum::<u32>())
        + u64::from(d.min(*DAYS.get(m as usize - 1)?))
        - 1;
    u32::try_from(days).ok().filter(|&day| day != u32::MAX)
}
fn election_add_months(day: u32, months: u32) -> u32 {
    if day == u32::MAX {
        return u32::MAX;
    }
    let (y, m, d) = aoww_world::date_of(day);
    let total = y as u64 * 12 + m as u64 - 1 + months as u64;
    u32::try_from(total / 12)
        .ok()
        .and_then(|year| election_calendar_day((year, aoww_types::cast::to_u32(total % 12 + 1), d)))
        .unwrap_or(u32::MAX)
}
pub fn initialize_elections(w: &mut World) {
    let day = w.day;
    let (books, read) = split_country_books(w);
    books.countries.elections = read
        .st
        .initial_elections
        .iter()
        .map(|history| {
            let mut state = ElectionState::default();
            if let Some(e) = history {
                state.allowed = e.allowed;
                state.frequency_months = e.frequency_months.unwrap_or(0);
                if let Some(date) = e.last_election {
                    state.set_date(date);
                }
                reschedule_election(&mut state, day);
            }
            state
        })
        .collect();
}

pub fn set_election_politics(w: &mut World, country: CountryId, block: &aoww_script::Script) {
    let day = w.day;
    let Some(state) = split_country_books(w).0.countries.elections.get_mut(country.index()) else { return };
    let mut changed = false;
    if let Some(value) = block.get_str("elections_allowed")
        && (value == "yes" || value == "no")
    {
        state.allowed = value == "yes";
        changed = true;
    }
    if let Some(value) = block
        .get("election_frequency")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 1.0 && *v <= u16::MAX as f64 && v.fract() == 0.0)
    {
        state.frequency_months = aoww_types::cast::f64_to_u32(value);
        changed = true;
    }
    if let Some(date) = block
        .get_str("last_election")
        .and_then(aoww_data::world_data::parse_history_date)
        .filter(|&(y, m, d)| election_calendar_day((y.max(1936), m, d)).is_some())
    {
        state.set_date(date);
        changed = true;
    }
    if changed {
        reschedule_election(state, day);
    }
}

pub fn hold_country_election(w: &mut World, host: &dyn PoliticsHost, country: CountryId) {
    let c = country.index();
    if c >= w.st.n_countries || !w.alive.get(c).copied().unwrap_or(false) {
        return;
    }
    let day = w.day;
    let Some(e) = split_country_books(w).0.countries.elections.get_mut(c) else { return };
    e.set_date(aoww_world::date_of(day));
    e.next_day = if e.frequency_months == 0 { u32::MAX } else { election_add_months(day, e.frequency_months) };
    host.fire_on_action(w, "on_new_term_election", country, country.raw());
}

pub fn tick_elections(w: &mut World, host: &dyn PoliticsHost) {
    for c in 0..w.st.n_countries {
        let Some(state) = w.countries.elections.get(c) else { continue };
        if w.alive.get(c).copied().unwrap_or(false) && state.allowed && state.next_day != u32::MAX && w.day >= state.next_day {
            hold_country_election(w, host, CountryId(aoww_types::cast::to_u16(c)));
        }
    }
}

pub fn reschedule_election(e: &mut ElectionState, today: u32) {
    e.next_day = initial_election_anchor(e.date(), e.frequency_months)
        .map(|first| if first > today { first } else { next_election_day(first, e.frequency_months, today) })
        .unwrap_or(u32::MAX);
}

pub fn election_valid(e: &ElectionState) -> bool {
    if e.frequency_months > u16::MAX as u32 {
        return false;
    }
    if e.year == 0 {
        return e.month == 0 && e.day == 0 && e.next_day == u32::MAX;
    }
    if !(1..=12).contains(&e.month) || !(1..=31).contains(&e.day) || election_calendar_day((e.year.max(1936), e.month, e.day)).is_none() {
        return false;
    }
    if e.frequency_months == 0 {
        return e.next_day == u32::MAX;
    }
    let Some(first) = initial_election_anchor(e.date(), e.frequency_months) else {
        return e.next_day == u32::MAX;
    };
    e.next_day != u32::MAX
        && (e.next_day == first || e.next_day == next_election_day(first, e.frequency_months, e.next_day.saturating_sub(1)))
}

/// Election term scheduling (docs/country.md#elections). The world layer
/// owns the per-country election state (wiring spec in that section); the
/// date math here is its tested core.
///
/// The first term day strictly after `day` for a country whose last
/// election was `last_day` with a `freq_months` cadence: every whole
/// cadence after the anchor, skipping the terms already passed (the
/// old-save migration advances the anchor this way without firing the
/// missed elections). `u32::MAX` when the cadence is 0.
pub fn next_election_day(last_day: u32, freq_months: u32, day: u32) -> u32 {
    if freq_months == 0 || last_day == u32::MAX {
        return u32::MAX;
    }
    if day == u32::MAX {
        return u32::MAX;
    }
    // Twelve terms visit every reachable month and stabilize month-end
    // clamping. Subsequent blocks repeat on the fixed 365-day calendar.
    let mut last = last_day;
    for _ in 0..12 {
        let next = election_add_months(last, freq_months);
        if next <= last {
            return u32::MAX;
        }
        if next > day {
            return next;
        }
        last = next;
    }
    let block = u64::from(freq_months) * 365;
    let skip = u64::from(day - last) / block * block;
    last += aoww_types::cast::to_u32(skip);
    loop {
        let next = election_add_months(last, freq_months);
        if next <= last {
            return u32::MAX;
        }
        if next > day {
            return next;
        }
        last = next;
    }
}

/// The election anchor a country history implies at the campaign start:
/// `last_election` advanced by whole cadences until it falls inside the
/// 1936 calendar. `World::day_of` clamps earlier years into 1936, which
/// would silently move a pre-campaign anchor (LIT's 1926.5.8 with a
/// 120-month cadence must anchor at 1936.5.8, not 1936.5.8-as-clamped —
/// the same spot here, but e.g. FRA's 1932.5.1 must land on 1936.5.1, not
/// on its clamped twin), so the raw date advances in the calendar first.
/// `None` without a cadence, or when the history wrote no `last_election`
/// (no vanilla country does while allowing elections).
pub fn initial_election_anchor(last_election: Option<(u32, u32, u32)>, freq_months: u32) -> Option<u32> {
    if freq_months == 0 {
        return None;
    }
    const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let advance = |(y, m, d): (u32, u32, u32), months: u32| {
        let total = y as u64 * 12 + m as u64 - 1 + months as u64;
        u32::try_from(total / 12)
            .ok()
            .map(|y| (y, aoww_types::cast::to_u32(total % 12 + 1), d.min(MONTH_DAYS.get((total % 12) as usize).copied().unwrap_or(31))))
    };
    let mut date = last_election?;
    if date.0 == 0 || !(1..=12).contains(&date.1) || !(1..=31).contains(&date.2) {
        return None;
    }
    // Whole months before January 1936 are advanced away; a 1936.1 date is
    // already inside the campaign.
    while (date.0, date.1) < (1936, 1) {
        date = advance(date, freq_months)?;
    }
    election_calendar_day(date)
}

#[cfg(test)]
mod calendar_tests {
    use super::{ElectionState, election_add_months, election_valid, next_election_day};
    #[test]
    fn deadline_validation_is_bounded_and_preserves_month_end_clamps() {
        let mut e = ElectionState { year: 1936, month: 1, day: 31, frequency_months: 1, ..Default::default() };
        assert!(!election_valid(&e));
        e.frequency_months = 0;
        assert!(election_valid(&e));
        for freq in [1, 2, 5, 12, 17, 48] {
            let mut prior = 30;
            for _ in 0..100 {
                let expected = election_add_months(prior, freq);
                assert_eq!(next_election_day(30, freq, prior), expected);
                assert_eq!(next_election_day(30, freq, expected - 1), expected);
                prior = expected;
            }
        }
        assert_eq!(next_election_day(30, 1, u32::MAX - 1), u32::MAX);
    }
}
