//! Typed war-goal terms, legacy permanent rights and the v170 save tail.
use super::{Bin, NONE, PoliticsHost, World};
use aoww_diplomacy::wargoals::{WargoalBook, wargoal_expire_day_for_duration};
use aoww_types::CountryId;

pub fn wargoal_generator_states_valid(w: &World, states: &[u32]) -> bool {
    states.windows(2).all(|pair| matches!(pair, [a, b] if a < b))
        && states.iter().all(|&id| id != 0 && aoww_world::inspection::state_by_id(w, id).is_some())
}

/// A legacy right proves a target, but does not establish its type.
pub fn usable_wargoal_kind_answer(w: &World, country: CountryId, target: u16, kind: Option<&str>) -> Option<bool> {
    if country.index() >= w.st.n_countries || target as usize >= w.st.n_countries || kind.is_some_and(str::is_empty) {
        return None;
    }
    if !has_usable_wargoal(w, country, target) {
        return Some(false);
    }
    let Some(kind) = kind else {
        return Some(true);
    };
    let c = country.index();
    if w.statecraft
        .war_goals
        .wargoal_book
        .rows
        .get(c)?
        .iter()
        .any(|e| e.target == target && e.kind == kind && e.expire_day.is_none_or(|day| day > w.day))
    {
        return Some(true);
    }
    if !w.statecraft.war_goals.wargoal_book.manages(c, target) || w.statecraft.war_goals.wargoal_book.has_untyped(c, target) {
        return None;
    }
    Some(false)
}

/// Script create_wargoal: an omitted/zero expire means permanent; a
/// positive expire is a duration, independent of the native type default.
#[cfg(any(test, feature = "test-support"))]
pub fn grant_wargoal_with_duration(
    w: &mut World,
    host: &dyn PoliticsHost,
    country: CountryId,
    target: u16,
    kind: Option<&str>,
    days: u32,
) -> Result<(), String> {
    grant_wargoal_with_generator_duration(w, host, country, target, kind, days, None)
}

/// Pure permission gate, including before the next expiry scan. A bare
/// legacy target has no recoverable term and therefore remains permanent.
pub fn has_usable_wargoal(w: &World, country: CountryId, target: u16) -> bool {
    let c = country.index();
    if country == NONE
        || target == NONE
        || c >= w.st.n_countries
        || target as usize >= w.st.n_countries
        || country == target
        || !w.statecraft.war_goals.wargoals.get(c).is_some_and(|row| row.contains(&target))
    {
        return false;
    }
    if !w.statecraft.war_goals.wargoal_book.manages(c, target) || w.statecraft.war_goals.wargoal_book.has_untyped(c, target) {
        return true;
    }
    w.statecraft
        .war_goals
        .wargoal_book
        .rows
        .get(c)
        .is_some_and(|row| row.iter().any(|e| e.target == target && e.expire_day.is_none_or(|at| at > w.day)))
}

pub fn wargoal_book_valid(w: &World) -> bool {
    wargoal_book_candidate_valid(w, &w.statecraft.war_goals.wargoal_book)
}

/// Native type durations for justification grants. Script effects pass
/// their explicit expire value through grant_wargoal_with_duration.
pub fn grant_wargoal(w: &mut World, host: &dyn PoliticsHost, country: CountryId, target: u16, kind: Option<&str>) -> Result<(), String> {
    // Resolve the deadline before any expiry scan or legacy conversion:
    // overflow must reject the complete grant without changing the world.
    let deadline = match kind {
        Some(kind) => {
            let duration = w.st.wargoal_types.iter().find(|t| t.id == kind).and_then(|t| t.expire_days);
            wargoal_expire_day_for_duration(duration, kind, w.day)?
        }
        None => None,
    };
    grant_wargoal_checked(w, host, country, target, kind, deadline, None)
}

/// Generator IDs are the supplied native state targets, not a permission
/// whitelist for later peace demands. Unspecified and empty are distinct.
pub fn grant_wargoal_with_generator_duration(
    w: &mut World,
    host: &dyn PoliticsHost,
    country: CountryId,
    target: u16,
    kind: Option<&str>,
    days: u32,
    generator: Option<Vec<u32>>,
) -> Result<(), String> {
    let deadline = if days == 0 { None } else { Some(w.day.checked_add(days).ok_or("war goal expiry exceeds the day range")?) };
    grant_wargoal_checked(w, host, country, target, kind, deadline, generator)
}

/// A typed cancellation cannot consume another type or a permanent right.
/// Without a type, cancellation consumes all rights against the target.
pub fn remove_wargoal_kind(w: &mut World, country: CountryId, target: u16, kind: Option<&str>) -> bool {
    let Some(kind) = kind else { return consume_wargoal_target(w, country, target) };
    let c = country.index();
    if c >= w.st.n_countries {
        return false;
    }
    let removed = !w.statecraft.war_goals.wargoal_book.remove_kind(c, target, kind).is_empty();
    if removed
        && !w.statecraft.war_goals.wargoal_book.manages(c, target)
        && let Some(row) = w.statecraft.war_goals.wargoals.get_mut(c)
    {
        row.retain(|&t| t != target);
    }
    removed
}

pub fn consume_wargoal_target(w: &mut World, country: CountryId, target: u16) -> bool {
    let c = country.index();
    let Some(row) = w.statecraft.war_goals.wargoals.get_mut(c) else { return false };
    let before = row.len();
    row.retain(|&t| t != target);
    let book_removed = w.statecraft.war_goals.wargoal_book.remove_target(c, target);
    book_removed || before != row.len()
}

/// Stable typed expiry receipts, followed by actor ROOT/FROM, recipient PREV
/// hooks. All due rows are removed before callbacks, so reentrant grants do
/// not replay old receipts. This retains the engine's batched receipt order;
/// native diplomacy instead removes and calls back one row at a time.
pub fn expire_wargoals(w: &mut World, host: &dyn PoliticsHost) -> Vec<(u16, u16, String)> {
    let expired = w.statecraft.war_goals.wargoal_book.expire_due(w.day);
    for &(country, target, _) in &expired {
        if !w.statecraft.war_goals.wargoal_book.manages(country, target)
            && let Some(row) = w.statecraft.war_goals.wargoals.get_mut(country)
        {
            row.retain(|&t| t != target);
        }
    }
    let expired: Vec<_> = expired.into_iter().filter_map(|(c, target, kind)| u16::try_from(c).ok().map(|c| (c, target, kind))).collect();
    for &(actor, recipient, _) in &expired {
        host.fire_wargoal_expire_on_action(w, actor, recipient);
    }
    expired
}

fn grant_wargoal_checked(
    w: &mut World,
    host: &dyn PoliticsHost,
    country: CountryId,
    target: u16,
    kind: Option<&str>,
    deadline: Option<u32>,
    generator: Option<Vec<u32>>,
) -> Result<(), String> {
    let c = country.index();
    if country == NONE || target == NONE || c >= w.st.n_countries || target as usize >= w.st.n_countries || country == target {
        return Err("invalid war goal owner or target".into());
    }
    if kind.is_some_and(str::is_empty) {
        return Err("empty war goal type".into());
    }
    if deadline.is_some() && kind.is_none() {
        return Err("limited war goal requires a type".into());
    }
    if generator.is_some() && kind.is_none() {
        return Err("war goal generator requires a type".into());
    }
    if generator.as_ref().is_some_and(|states| !wargoal_generator_states_valid(w, states)) {
        return Err("invalid war goal generator state IDs".into());
    }
    if !wargoal_book_valid(w) {
        return Err("invalid war goal book".into());
    }
    // Prune due entries before first-registration-wins can swallow a goal
    // acquired exactly on its predecessor's expiry day.
    expire_wargoals(w, host);
    if w.statecraft.war_goals.wargoals.get(c).is_some_and(|row| row.contains(&target))
        && !w.statecraft.war_goals.wargoal_book.manages(c, target)
    {
        w.statecraft.war_goals.wargoal_book.register_untyped(c, target);
    }
    match kind {
        Some(kind) => {
            w.statecraft.war_goals.wargoal_book.register_with_generator(c, target, kind, deadline, generator.as_deref());
        }
        None => {
            w.statecraft.war_goals.wargoal_book.register_untyped(c, target);
        }
    }
    if let Some(row) = w.statecraft.war_goals.wargoals.get_mut(c)
        && !row.contains(&target)
    {
        row.push(target);
    }
    Ok(())
}

fn wargoal_book_candidate_valid(world: &World, book: &WargoalBook) -> bool {
    let n = world.st.n_countries;
    if book.rows.len() != n || book.untyped.len() != n || world.statecraft.war_goals.wargoals.len() != n {
        return false;
    }
    let valid_target = |c: usize, target: u16| {
        target != NONE
            && (target as usize) < n
            && target as usize != c
            && world.statecraft.war_goals.wargoals.get(c).is_some_and(|row| row.contains(&target))
    };
    for (c, row) in book.rows.iter().enumerate() {
        if row.windows(2).any(|w| matches!(w, [a, b] if (a.target, a.kind.as_str()) >= (b.target, b.kind.as_str())))
            || row.iter().any(|e| {
                !valid_target(c, e.target)
                    || e.kind.is_empty()
                    || e.expire_day == Some(0)
                    || e.generator.as_ref().is_some_and(|states| {
                        states.windows(2).any(|w| matches!(w, [a, b] if a >= b))
                            || states.iter().any(|&id| id == 0 || aoww_world::inspection::state_by_id(world, id).is_none())
                    })
            })
            || book.untyped.get(c).is_some_and(|untyped| untyped.iter().any(|&target| !valid_target(c, target)))
        {
            return false;
        }
    }
    // Alive status is deliberately not a shape constraint: death cleanup
    // can follow a previously saved grant on the next simulation tick.
    true
}

pub fn state_wargoal_book(w: &mut World, b: &mut Bin) {
    if b.writing() {
        if !wargoal_book_valid(w) {
            b.fail("invalid war goal book owner, target or membership");
            return;
        }
        b.item(&mut w.statecraft.war_goals.wargoal_book);
    } else {
        let mut candidate = WargoalBook::default();
        b.item(&mut candidate);
        if b.is_err() {
            return;
        }
        if !wargoal_book_candidate_valid(w, &candidate) {
            b.fail("invalid war goal book owner, target or membership");
            return;
        }
        w.statecraft.war_goals.wargoal_book = candidate;
    }
}
