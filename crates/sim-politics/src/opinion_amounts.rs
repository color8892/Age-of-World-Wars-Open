//! Mutable raw amounts for live opinion instances. Only deviations from the
//! reconstructible single-template amount need a v200 record.
use crate::opinion_modifiers::has_script_opinion_modifier;
use crate::{Bin, World};
pub use aoww_world::state::opinion_amounts::OpinionAmount;

pub fn opinion_template_raw(w: &World, id: &str) -> Option<(i64, i64, i64)> {
    let value = (*w.st.opinion_data.get(id)?)?;
    let extra = w.st.opinion_extra.get(id).copied().unwrap_or_default();
    // The trust defines are read as signed 16-bit opinion values.
    let (default_min, default_max) =
        (i32::from(aoww_types::cast::to_i16(w.st.defines.trust_min)), i32::from(aoww_types::cast::to_i16(w.st.defines.trust_max)));
    let t = aoww_diplomacy::opinion::template(value, extra.min_trust, extra.max_trust, default_min, default_max)?;
    Some((t.base, t.lo, t.hi))
}

pub fn opinion_effective_raw(w: &World, from: u16, to: u16, id: &str) -> Option<i64> {
    let (base, lo, hi) = opinion_template_raw(w, id)?;
    let raw = w
        .diplomacy
        .opinions
        .amounts
        .binary_search_by(|r| (r.from, r.to, r.id.as_str()).cmp(&(from, to, id)))
        .ok()
        .map_or(base, |idx| w.diplomacy.opinions.amounts.get(idx).map_or(base, |r| r.raw));
    Some(raw.clamp(lo, hi))
}

pub fn script_opinion_modifier_raw(w: &World, from: u16, to: u16, id: &str) -> Option<i64> {
    has_script_opinion_modifier(w, from, to, id).then(|| opinion_effective_raw(w, from, to, id)).flatten()
}

pub fn set_opinion_amount(w: &mut World, from: u16, to: u16, id: &str, raw: i64) {
    w.diplomacy.opinions.amounts.retain(|r| r.from != from || r.to != to || r.id != id);
    if opinion_template_raw(w, id).is_some_and(|(base, _, _)| raw != base) {
        w.diplomacy.opinions.amounts.push(OpinionAmount { from, to, id: id.to_owned(), raw });
        w.diplomacy.opinions.amounts.sort_by(|a, b| (a.from, a.to, &a.id).cmp(&(b.from, b.to, &b.id)));
    }
}

/// Normal native runtime calls the raw decay writer once when the calendar
/// month changes. Initialization's additional monthly pass is not replayed.
pub fn tick_opinion_decay(w: &mut World) -> Result<(), String> {
    if w.day == 0 || crate::date_of(w.day).2 != 1 || w.diplomacy.opinions.decay_day == Some(w.day) {
        return Ok(());
    }
    let mut updates = Vec::new();
    for (from, to, id) in &w.diplomacy.opinions.modifiers {
        let (base, lo, hi) = opinion_template_raw(w, id).ok_or_else(|| format!("unsupported opinion template: {id}"))?;
        let raw = w.diplomacy.opinions.amounts.iter().find(|r| r.from == *from && r.to == *to && r.id == *id).map_or(base, |r| r.raw);
        let decay = w.st.opinion_extra.get(id).map_or(0, |e| e.decay_raw.unwrap_or(e.decay_milli as i64 * 100));
        let changed = aoww_diplomacy::opinion::decayed(raw, decay, aoww_diplomacy::opinion::Template { base, lo, hi })
            .ok_or_else(|| format!("opinion decay outside ordinary signed64 domain: {id}"))?;
        updates.push((*from, *to, id.clone(), changed));
    }
    for (from, to, id, raw) in updates {
        set_opinion_amount(w, from, to, &id, raw);
    }
    w.diplomacy.opinions.decay_day = Some(w.day);
    Ok(())
}

/// The native aggregate truncates each live instance before adding it.
/// Public milli projections remain available separately for presentation.
pub fn script_opinion_whole_milli(w: &World, from: u16, to: u16, trade: bool) -> Option<i64> {
    w.diplomacy
        .opinions
        .modifiers
        .iter()
        .filter(|(a, b, id)| {
            *a == from
                && *b == to
                && w.st.opinion_extra.get(id).is_some_and(|e| e.trade) == trade
                && has_script_opinion_modifier(w, from, to, id)
        })
        .try_fold(0i64, |total, (_, _, id)| {
            total.checked_add(aoww_diplomacy::opinion::whole_milli(script_opinion_modifier_raw(w, from, to, id)?))
        })
}

pub fn state_opinion_amounts(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.diplomacy.opinions.amounts);
    if b.is_err() {
        return;
    }
    let mut present = if b.writing() { u8::from(w.diplomacy.opinions.decay_day.is_some()) } else { 0 };
    b.item(&mut present);
    match present {
        0 => {
            if !b.writing() {
                w.diplomacy.opinions.decay_day = None;
            }
        }
        1 => {
            let mut day = w.diplomacy.opinions.decay_day.unwrap_or(0);
            b.item(&mut day);
            if !b.writing() {
                w.diplomacy.opinions.decay_day = Some(day);
            }
        }
        _ => b.fail("invalid opinion decay cursor presence"),
    }
    if w.diplomacy.opinions.decay_day.is_some_and(|day| day == 0 || day > w.day || crate::date_of(day).2 != 1) {
        b.fail("invalid opinion decay calendar cursor");
    }
    if w.diplomacy.opinions.amounts.windows(2).any(|r| matches!(r, [a, b] if (a.from, a.to, &a.id) >= (b.from, b.to, &b.id)))
        || w.diplomacy.opinions.amounts.iter().any(|r| {
            !w.diplomacy.opinions.modifiers.contains(&(r.from, r.to, r.id.clone()))
                || opinion_template_raw(w, &r.id).is_none_or(|(base, lo, hi)| r.raw == base || r.raw < lo || r.raw > hi)
        })
    {
        b.fail("invalid live opinion amounts");
    }
}
