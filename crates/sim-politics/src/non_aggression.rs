//! Non-aggression pacts: signing and dissolving them (diplomatic requests and the
//! `diplomatic_relation` script effect), their 48-month term and when a country may break one.
//! See docs/country.md#claude-non-aggression.
use crate::{Division, PoliticsHost, World, template_of};
use aoww_types::CountryId;

pub use aoww_types::outcomes::NapBreakRefusal;

/// `day` plus `months` calendar months (the day of the month kept, or the month's last day).
/// The campaign calendar has 365 days a year and no leap day, as `date_of` does.
pub fn add_months(day: u32, months: u32) -> u32 {
    const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let (y, m, d) = crate::date_of(day);
    let total = y * 12 + (m - 1) + months;
    let (year, month) = (total / 12, (total % 12) as usize);
    crate::day_of((year, aoww_types::cast::to_u32(month) + 1, d.min(MONTH_DAYS.get(month).copied().unwrap_or(31))))
}

/// Whole calendar months from `from` to `to` (0 when `to` is not later).
pub fn months_between(from: u32, to: u32) -> u32 {
    let ((y1, m1, d1), (y2, m2, d2)) = (crate::date_of(from), crate::date_of(to));
    let months = (y2 * 12 + m2) as i64 - (y1 * 12 + m1) as i64 - i64::from(d2 < d1);
    aoww_types::cast::to_u32(months.max(0))
}

/// Signs a pact between two living countries not at war with each other, for `NAP_EXPIRY_MONTHS`
/// from today. False (and no second record) when it is not possible or one is already active.
pub fn sign_non_aggression(w: &mut World, a: u16, b: u16) -> bool {
    let n = w.st.n_countries;
    if a == b
        || a as usize >= n
        || b as usize >= n
        || w.alive.get(a as usize) != Some(&true)
        || w.alive.get(b as usize) != Some(&true)
        || w.wars.at_war(a, b)
        || aoww_world::inspection::non_aggression_until(w, a, b).is_some()
    {
        return false;
    }
    // An expired record of the same pair is replaced, not kept beside the new one.
    w.diplomacy.non_aggression.retain(|&(x, y, _, _)| (x, y) != (a.min(b), a.max(b)));
    let until = add_months(w.day, w.st.defines.nap_expiry_months);
    w.diplomacy.non_aggression.push((a.min(b), a.max(b), until, w.day));
    true
}

/// May `a` break its pact with `b` now? Not in the first `NAP_UNBREAKABLE_MONTHS` and not without a
/// common border; after that the forces `a` holds on the border must be at least a ratio of
/// `b`'s that falls with the pact's age (`NAP_BREAK_FORCE_BALANCE_1..3`, one step every
/// `NAP_FORCE_BALANCE_RULE_MONTHS`).
pub fn can_break_non_aggression(w: &World, host: &dyn PoliticsHost, a: u16, b: u16) -> Result<(), NapBreakRefusal> {
    let Some(signed) = non_aggression_signed(w, a, b) else { return Err(NapBreakRefusal::NoPact) };
    let df = &w.st.defines;
    let age = months_between(signed, w.day);
    if age < df.nap_unbreakable_months {
        return Err(NapBreakRefusal::Unbreakable { months_left: df.nap_unbreakable_months - age });
    }
    let (own, theirs, border) = border_forces(w, host, a, b);
    if !border {
        return Err(NapBreakRefusal::NoCommonBorder);
    }
    let stage = ((age - df.nap_unbreakable_months) / df.nap_force_balance_rule_months.max(1)).min(2) as usize;
    let needed = df.nap_break_force_balance.get(stage).copied().unwrap_or(0.0);
    if (own as f32) < needed * theirs as f32 {
        return Err(NapBreakRefusal::TooFewForces { own, theirs, needed });
    }
    Ok(())
}

/// The day the active pact between `a` and `b` was signed.
pub fn non_aggression_signed(w: &World, a: u16, b: u16) -> Option<u32> {
    w.diplomacy
        .non_aggression
        .iter()
        .find(|&&(x, y, until, _)| x == a.min(b) && y == a.max(b) && until > w.day)
        .map(|&(_, _, _, signed)| signed)
}

/// Ends the pact between `a` and `b`, whatever its age. False when there was none.
pub fn dissolve_non_aggression(w: &mut World, a: u16, b: u16) -> bool {
    let before = w.diplomacy.non_aggression.len();
    w.diplomacy.non_aggression.retain(|&(x, y, _, _)| (x, y) != (a.min(b), a.max(b)));
    w.diplomacy.non_aggression.len() != before
}

/// The land forces `a` and `b` hold along their common border, in battalions: the divisions of
/// each standing on a province of its own that touches a province of the other. Also whether
/// the countries touch at all.
pub fn border_forces(w: &World, host: &dyn PoliticsHost, a: u16, b: u16) -> (i64, i64, bool) {
    let touching = |p: usize, other: u16| {
        w.st.map
            .neighbors(p)
            .iter()
            .any(|&q| w.controller.get(q as usize).is_some_and(|&c| c == other) && w.st.land.get(q as usize) == Some(&true))
    };
    let mut border = false;
    let mut on_border = vec![false; w.controller.len()];
    for (p, (&land, &c)) in w.st.land.iter().zip(w.controller.iter()).enumerate() {
        if !land {
            continue;
        }
        if (c == a && touching(p, b)) || (c == b && touching(p, a)) {
            if let Some(slot) = on_border.get_mut(p) {
                *slot = true;
            }
            border = true;
        }
    }
    let battalions = |d: &Division| -> i64 {
        template_of(&w.training_state.templates, d).map_or(9, |t| t.battalion_counts().iter().map(|&n| n as i64).sum())
    };
    let (mut fa, mut fb) = (0, 0);
    for d in w.divisions.iter().filter(|d| d.strength > 0 && (d.owner == a || d.owner == b) && !host.division_at_sea(w, d.id)) {
        if on_border.get(d.loc as usize) == Some(&true) && w.controller.get(d.loc as usize) == Some(&d.owner) {
            if d.owner == a { fa += battalions(d) } else { fb += battalions(d) }
        }
    }
    (fa, fb, border)
}

/// `DiplomacyCommand::BreakNonAggression`.
pub fn break_non_aggression(w: &mut World, host: &dyn PoliticsHost, owner: CountryId, target: u16) {
    if can_break_non_aggression(w, host, owner.raw(), target).is_ok() {
        dissolve_non_aggression(w, owner.raw(), target);
    }
}

/// `diplomatic_relation = { country = target relation = ... active = yes|no }` in the scope of
/// `country`. Returns false for a relation or a target the engine cannot model (the caller
/// records it in the script audit). The pact is mutual; guarantees and military access go from
/// the scoped country to `target`, as `give_guarantee` and `has_military_access_to` have them.
pub fn set_diplomatic_relation(w: &mut World, country: CountryId, target: u16, relation: &str, active: bool) -> bool {
    let n = w.st.n_countries;
    if country == target || country.index() >= n || target as usize >= n || (active && w.alive.get(target as usize) != Some(&true)) {
        return false;
    }
    match relation {
        "non_aggression_pact" => {
            if active {
                // Already active counts as done; a pact cannot start between countries at war.
                aoww_world::inspection::non_aggression_until(w, country.raw(), target).is_some()
                    || sign_non_aggression(w, country.raw(), target)
            } else {
                dissolve_non_aggression(w, country.raw(), target);
                true
            }
        }
        "guarantee" => {
            let Some(guarantees) = w.diplomacy.guarantees.get_mut(country.index()) else {
                return false;
            };
            if active {
                if !guarantees.contains(&target) {
                    guarantees.push(target);
                }
            } else {
                guarantees.retain(|&g| g != target);
            }
            true
        }
        "military_access" => {
            let pair = (country.raw(), target);
            if active {
                if !w.diplomacy.military_access.contains(&pair) {
                    w.diplomacy.military_access.push(pair);
                }
            } else {
                w.diplomacy.military_access.retain(|&p| p != pair);
            }
            true
        }
        _ => false,
    }
}
