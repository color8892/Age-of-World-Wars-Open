//! Balance of power (v141): a country's active balance from `common/bop`, its value moving each
//! day by `power_balance_daily` + `power_balance_weekly` / 7, the range it falls in (whose
//! modifiers apply and whose `on_activate` / `on_deactivate` run on entering / leaving it), and the
//! static modifiers scripts attach to it. See docs/scripting.md#balance-of-power.
use super::{Bin, World};
pub use aoww_world::state::power_balance::PowerBalance;

/// The country's active balance when it is `id` (any balance when `id` is None).
pub(crate) fn power_balance_of<'a>(w: &'a World, c: u16, id: Option<&str>) -> Option<(&'a PowerBalance, &'a crate::bop::BopDef, f64)> {
    let pb = w.countries.power_balance_state.get(c as usize)?.as_ref()?;
    let def = w.st.bop.defs.get(pb.def as usize)?;
    if id.is_some_and(|id| id != def.id) {
        return None;
    }
    Some((pb, def, w.countries.power_balance.get(c as usize).copied().flatten().unwrap_or(def.initial_value)))
}

/// Daily change of the balance: `power_balance_daily` + `power_balance_weekly` / 7 from the
/// country's modifiers (ideas, leader traits, the active range) and the balance's own static
/// modifiers.
pub(crate) fn power_balance_daily_change(w: &World, c: u16) -> f64 {
    let Some((pb, _, _)) = power_balance_of(w, c, None) else { return 0.0 };
    let Some(m) = w.countries.country_mods.get(c as usize) else { return 0.0 };
    let (mut daily, mut weekly) = (m.power_balance_daily as f64, m.power_balance_weekly as f64);
    for id in &pb.modifiers {
        for (key, v) in w.st.bop.static_modifiers.get(id).into_iter().flatten() {
            match key.as_str() {
                "power_balance_daily" => daily += v,
                "power_balance_weekly" => weekly += v,
                _ => {}
            }
        }
    }
    daily + weekly / 7.0
}

/// Same sources/order as power_balance_country_modifiers: the active direct balance/side
/// blocks, the stored active range, then attached static modifiers in saved order.
#[cfg(feature = "test-support")]
pub(crate) fn bop_starting_compliance_raw(w: &World, owner: aoww_types::CountryId) -> Result<i64, String> {
    use crate::modifiers::FixedModifiers;
    const KEY: &str = "starting_compliance";
    let c = owner.index();
    if c >= w.st.n_countries {
        return Err("invalid BOP starting compliance country".into());
    }
    let Some(pb) = w.countries.power_balance_state.get(c).ok_or("invalid BOP state dimension")?.as_ref() else {
        return Ok(0);
    };
    let def = w.st.bop.defs.get(pb.def as usize).ok_or("unknown active BOP definition")?;
    let empty = FixedModifiers::default();
    let mut total = FixedModifiers::default();
    let mut add = |raw: &FixedModifiers, legacy_has_key: bool| -> Result<(), String> {
        if raw.get(KEY).is_none() && legacy_has_key {
            return Err("BOP starting_compliance source lacks raw provenance".into());
        }
        total.accumulate_scaled(raw, 100_000);
        if total.get(KEY) == Some(None) {
            return Err("unresolved or overflowing BOP starting_compliance source".into());
        }
        Ok(())
    };
    for (_, block) in def.active_direct(pb.range) {
        add(&block.native, block.values.iter().any(|(key, _)| key == KEY))?;
    }
    if let Some(index) = pb.range {
        let range = def.ranges.get(index as usize).ok_or("unknown active BOP range")?;
        add(&range.native_modifiers, range.modifiers.iter().any(|(key, _)| key == KEY))?;
    }
    for id in &pb.modifiers {
        let legacy = w.st.bop.static_modifiers.get(id).ok_or("unknown active BOP static modifier")?;
        add(w.st.bop.static_native_modifiers.get(id).unwrap_or(&empty), legacy.iter().any(|(key, _)| key == KEY))?;
    }
    total.get(KEY).unwrap_or(Some(0)).ok_or_else(|| "unresolved BOP starting_compliance total".into())
}

pub(crate) use aoww_world::shared_reads::power_balance_country_modifiers;

/// `set_power_balance`: starts balance `id` (at `set_value`, else its `initial_value`) or, when it
/// is already the active one, changes its sides and, with `set_value`, its value.
pub(crate) fn set_power_balance(w: &mut World, c: u16, id: &str, left: Option<&str>, right: Option<&str>, value: Option<f64>) -> bool {
    let Some((d, def)) = w.st.bop.def(id) else { return false };
    let side = |s: Option<&str>, default: &str| def.side(s.unwrap_or(default)).or_else(|| def.side(default)).unwrap_or(0);
    let (left, right) = (side(left, &def.left_side), side(right, &def.right_side));
    let initial = def.initial_value;
    let i = c as usize;
    let Some(slot) = w.countries.power_balance_state.get_mut(i) else { return false };
    match slot {
        Some(pb) if pb.def == d => {
            pb.left = left;
            pb.right = right;
            if let Some(v) = value
                && let Some(cell) = w.countries.power_balance.get_mut(i)
            {
                *cell = Some(v.clamp(-1.0, 1.0));
            }
        }
        slot => {
            *slot = Some(PowerBalance { def: d, left, right, range: None, modifiers: Vec::new() });
            if let Some(cell) = w.countries.power_balance.get_mut(i) {
                *cell = Some(value.unwrap_or(initial).clamp(-1.0, 1.0));
            }
            // A new balance brings its own direct blocks and drops the old balance's
            // sources even when no range is entered.
            if !update_power_balance_range(w, c) {
                crate::sim::world_country::refresh_country_mods_of(w, c);
            }
            return true;
        }
    }
    update_power_balance_range(w, c);
    true
}

pub(crate) fn add_power_balance_value(w: &mut World, c: u16, id: &str, delta: f64) -> bool {
    if power_balance_of(w, c, Some(id)).is_none() || !delta.is_finite() {
        return false;
    }
    let Some(v) = w.countries.power_balance.get_mut(c as usize) else { return false };
    *v = Some((v.unwrap_or(0.0) + delta).clamp(-1.0, 1.0));
    update_power_balance_range(w, c);
    true
}

pub(crate) fn remove_power_balance(w: &mut World, c: u16, id: &str) -> bool {
    if power_balance_of(w, c, Some(id)).is_none() {
        return false;
    }
    if let Some(slot) = w.countries.power_balance_state.get_mut(c as usize) {
        *slot = None;
    }
    if let Some(slot) = w.countries.power_balance.get_mut(c as usize) {
        *slot = None;
    }
    crate::sim::world_country::refresh_country_mods_of(w, c);
    true
}

/// Adds (`on`) or removes a static modifier of the active balance `id`.
pub(crate) fn set_power_balance_modifier(w: &mut World, c: u16, id: &str, modifier: &str, on: bool) -> bool {
    if power_balance_of(w, c, Some(id)).is_none() || (on && !w.st.bop.static_modifiers.contains_key(modifier)) {
        return false;
    }
    let Some(pb) = w.countries.power_balance_state.get_mut(c as usize).and_then(Option::as_mut) else { return false };
    match (pb.modifiers.binary_search_by(|m| m.as_str().cmp(modifier)), on) {
        (Err(at), true) => pb.modifiers.insert(at, modifier.to_owned()),
        (Ok(at), false) => {
            pb.modifiers.remove(at);
        }
        _ => return false,
    }
    crate::sim::world_country::refresh_country_mods_of(w, c);
    true
}

/// Moves the active range to the one holding the value, running the old range's
/// `on_deactivate` and the new one's `on_activate` in the country's scope. Returns whether
/// the range changed (and the country modifiers were refreshed).
fn update_power_balance_range(w: &mut World, c: u16) -> bool {
    let Some((pb, def, value)) = power_balance_of(w, c, None) else { return false };
    let new = def.range_at(value);
    if pb.range == new {
        return false;
    }
    let old = pb.range.and_then(|r| def.ranges.get(r as usize)).and_then(|r| r.on_deactivate.clone());
    let activate = new.and_then(|r| def.ranges.get(r as usize)).and_then(|r| r.on_activate.clone());
    if let Some(pb) = w.countries.power_balance_state.get_mut(c as usize).and_then(Option::as_mut) {
        pb.range = new;
    }
    crate::sim::world_country::refresh_country_mods_of(w, c);
    if let Some(s) = old {
        crate::script::effect_dispatch::run_effects(w, &s, c);
    }
    if let Some(s) = activate {
        crate::script::effect_dispatch::run_effects(w, &s, c);
    }
    true
}

/// Daily: every active balance moves by its daily change.
pub(super) fn tick_power_balance(w: &mut World) {
    for c in 0..aoww_types::cast::to_u16(w.countries.power_balance_state.len()) {
        if w.countries.power_balance_state.get(c as usize).is_none_or(Option::is_none) || !w.alive.get(c as usize).copied().unwrap_or(false)
        {
            continue;
        }
        let change = power_balance_daily_change(w, c);
        if change != 0.0
            && let Some(v) = w.countries.power_balance.get_mut(c as usize)
        {
            *v = Some((v.unwrap_or(0.0) + change).clamp(-1.0, 1.0));
            update_power_balance_range(w, c);
        }
    }
}

pub(super) fn state_power_balance(w: &mut World, b: &mut Bin) {
    b.vec_len(&mut w.countries.power_balance_state, w.st.n_countries);
    let defs = &w.st.bop.defs;
    let invalid = w.countries.power_balance_state.iter().enumerate().any(|(c, pb)| {
        let Some(pb) = pb else { return false };
        let Some(def) = defs.get(pb.def as usize) else { return true };
        w.countries.power_balance.get(c).copied().flatten().is_none()
            || pb.left as usize >= def.sides.len().max(1)
            || pb.right as usize >= def.sides.len().max(1)
            || pb.range.is_some_and(|r| r as usize >= def.ranges.len())
            || pb.modifiers.windows(2).any(|p| matches!(p, [a, b] if a >= b))
    });
    if invalid {
        b.fail("invalid balance of power");
    }
}
