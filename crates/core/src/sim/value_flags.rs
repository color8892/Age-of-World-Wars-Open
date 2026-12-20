//! Script state with a number or a timeout: country and state flags with a value, a set day and an
//! expiry, victory points added by effects, resistance targets added for a while, and the rules that force resistance on or off (v105).
pub use aoww_world::state::value_flags::{FlagInfo, FlagRecord, ResistanceMod, ResistanceRule};

use super::{NONE, World};
use crate::save::Bin;
use crate::sim::occupation_world_runtime::occupation_selected_country;
use crate::sim::occupation_world_runtime::occupation_selected_eligibility;
use crate::sim::resistance_rules::resistance_eligibility;
use crate::sim::resistance_rules::resistance_eligibility_for;

pub use aoww_sim_politics::value_flags::{COUNTRY, STATE};
pub(crate) use aoww_sim_politics::value_flags::{
    add_resistance_rule, add_victory_points, clear_flag_info, flag_info_of, modify_flag_value, set_flag_info, tick_value_flags,
};
pub use aoww_world::inspection::resisting_country;

/// A province's victory points: the game's plus what scripts added.
pub use aoww_world::vp_of;

/// Boolean consumer for resolved simulation inputs. Query/interpreter callers
/// that must preserve Unknown use `resistance_eligibility` directly.
pub fn resists(w: &World, i: usize, occupier: u16) -> bool {
    resistance_eligibility(w, i, occupier).unwrap_or(false)
}

/// The optional fields of `has_country_flag = { flag = X value < 3 days > 10 date > 1939.9.1 }`:
/// the value, the days since it was set and the date it was set on. `None`: a field not understood.
pub(crate) fn flag_fields_hold(w: &World, block: &crate::pdx::Script, kind: u8, index: u32, name: &str) -> Option<bool> {
    let info = flag_info_of(w, kind, index, name);
    for item in &block.items {
        let Some(key) = item.key.as_deref() else { continue };
        let actual = match key {
            "flag" => continue,
            "value" => info.value,
            "days" => w.day.saturating_sub(info.set_day) as f64,
            "date" => info.set_day as f64,
            _ => return None,
        };
        let wanted = if key == "date" { item.value.as_str().and_then(crate::script::date_day)? as f64 } else { item.value.as_f64()? };
        if !crate::script::cmp(actual, item.op, wanted) {
            return Some(false);
        }
    }
    Some(true)
}

/// An installed identity uses the native effect's live active guard. Do
/// not rewrite it through the old override representation. A full inactive
/// install needs the native seed/modifier/group lifecycle inputs first.
pub(crate) fn start_resistance(w: &mut World, state: usize, country: Option<u16>) -> Result<(), String> {
    if state >= w.st.states.len() {
        return Err("invalid resistance state".into());
    }
    if occupation_selected_country(w, state).is_some() {
        let controller = crate::sim::world_map_state::state_holder(w, state);
        match occupation_selected_eligibility(w, state, controller) {
            Some(true) => return Ok(()),
            None => return Err("unresolved installed resistance eligibility".into()),
            Some(false) => {}
        }
        if let Some(requested) = country {
            // Reject an ineligible or non-core explicit
            // request without changing the already installed state.
            if !crate::sim::world_map_state::state_has_core(w, aoww_types::CountryId(requested), state) {
                return Ok(());
            }
            match resistance_eligibility_for(w, state, controller, requested) {
                Some(false) => return Ok(()),
                None => return Err("unresolved requested resistance eligibility".into()),
                Some(true) => {}
            }
        }
        return Err("resistance installation requires resolved native initializer and group lifecycle inputs".into());
    }
    legacy_start_resistance(w, state, country);
    Ok(())
}

/// Compatibility behavior for unrepresented old identity history only.
/// This seeding/override approximation is not the native initializer.
fn legacy_start_resistance(w: &mut World, state: usize, country: Option<u16>) {
    if let Some(c) = country {
        let s = aoww_types::cast::to_u32(state);
        w.occupation.resistance_country.retain(|&(x, _)| x != s);
        if w.st.states.get(state).and_then(|s| w.st.orig_owner.get(s.capital as usize)).copied() != Some(aoww_types::CountryId(c)) {
            w.occupation.resistance_country.push((s, c));
            w.occupation.resistance_country.sort_unstable();
        }
    }
    if let Some(slot) = w.occupation.state_resistance.get_mut(state)
        && *slot == 0
    {
        *slot = aoww_types::cast::f32_to_u16((w.st.defines.initial_state_resistance * 100.0).round().clamp(1.0, 10_000.0));
    }
}

/// Save format section: flag info, added victory points, resistance targets, resistance
/// rules and resisting countries.
pub(crate) fn state_value_flags(world: &mut World, b: &mut Bin) {
    let mut records: Vec<FlagRecord> = if b.writing() {
        world
            .script_vars
            .flag_info
            .iter()
            .map(|((kind, index, name), f)| FlagRecord {
                kind: *kind,
                index: *index,
                name: name.clone(),
                set_day: f.set_day,
                expires: f.expires.unwrap_or(u32::MAX),
                value: f.value,
            })
            .collect()
    } else {
        Vec::new()
    };
    b.vec(&mut records);
    b.vec(&mut world.countries.vp_extra);
    b.vec(&mut world.occupation.resistance_mods);
    b.vec(&mut world.occupation.resistance_rules);
    b.vec(&mut world.occupation.resistance_country);
    let ns = world.st.states.len();
    let bad_tag = |c: u16| c != NONE && c as usize >= world.st.n_countries;
    if world.occupation.resistance_rules.iter().any(|r| r.state as usize >= ns || bad_tag(r.occupier) || bad_tag(r.occupied))
        || world.occupation.resistance_country.iter().any(|&(s, c)| s as usize >= ns || c == NONE || bad_tag(c))
        || world.occupation.resistance_country.windows(2).any(|w| matches!(w, [a, b] if a.0 >= b.0))
    {
        b.fail("invalid resistance rules");
        return;
    }
    let mut seen = std::collections::BTreeSet::new();
    for r in &records {
        let flags = match r.kind {
            COUNTRY => world.script_vars.flags.get(r.index as usize),
            STATE => world.script_vars.state_flags.get(r.index as usize),
            _ => None,
        };
        if r.name.is_empty()
            || !flags.is_some_and(|f| f.contains(&r.name))
            || !r.value.is_finite()
            || r.set_day > world.day
            || r.expires < r.set_day
            || !seen.insert((r.kind, r.index, &r.name))
        {
            b.fail("invalid flag info");
            return;
        }
    }
    if world.countries.vp_extra.windows(2).any(|pair| matches!(pair, [a, b] if a.0 >= b.0))
        || world.countries.vp_extra.iter().any(|&(p, v)| {
            world.st.vp.get(p as usize).is_none_or(|&base| v == 0 || !(0..=i64::from(i32::MAX)).contains(&(i64::from(base) + i64::from(v))))
        })
        || world.occupation.resistance_mods.iter().any(|m| {
            m.state as usize >= world.st.states.len()
                || [m.occupied, m.occupier].iter().any(|&c| c != NONE && c as usize >= world.st.n_countries)
        })
    {
        b.fail("invalid script victory points or resistance targets");
        return;
    }
    if !b.writing() {
        world.script_vars.flag_info.clear();
        for r in records {
            world.script_vars.flag_info.insert(
                (r.kind, r.index, r.name),
                FlagInfo { set_day: r.set_day, expires: (r.expires != u32::MAX).then_some(r.expires), value: r.value },
            );
        }
    }
}
