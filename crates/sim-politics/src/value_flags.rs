//! Script flags, expiry and occupation modifiers.
use crate::world_view::split_country_books;
use aoww_world::state::value_flags::{FlagInfo, ResistanceRule};
use aoww_world::{NONE, World};

/// Flag owners: a country (index into the tags) or a state (index into `Static::states`).
pub const COUNTRY: u8 = 0;
pub const STATE: u8 = 1;

/// Records that flag `name` of the owner was just set, with an optional value and lifetime in days.
pub fn set_flag_info(w: &mut World, kind: u8, index: u32, name: &str, value: Option<f64>, days: Option<f64>) {
    let info = FlagInfo {
        set_day: w.day,
        expires: days.map(|d| w.day.saturating_add(aoww_types::cast::f64_to_u32(d.max(0.0)))),
        value: value.unwrap_or(1.0),
    };
    w.script_vars.flag_info.insert((kind, index, name.to_owned()), info);
}

pub fn clear_flag_info(w: &mut World, kind: u8, index: u32, name: &str) {
    w.script_vars.flag_info.remove(&(kind, index, name.to_owned()));
}

/// Unrecorded initial flags start at day zero. Old saves materialize their load day once.
pub fn flag_info_of(w: &World, kind: u8, index: u32, name: &str) -> FlagInfo {
    w.script_vars.flag_info.get(&(kind, index, name.to_owned())).cloned().unwrap_or(FlagInfo { set_day: 0, expires: None, value: 1.0 })
}

/// `modify_country_flag` / `modify_state_flag`: adds to the value of a flag that exists.
pub fn modify_flag_value(w: &mut World, kind: u8, index: u32, name: &str, amount: f64) {
    let present = match kind {
        COUNTRY => w.script_vars.flags.get(index as usize),
        STATE => w.script_vars.state_flags.get(index as usize),
        _ => None,
    }
    .is_some_and(|flags| flags.contains(name));
    if !present || !amount.is_finite() {
        return;
    }
    let mut info = flag_info_of(w, kind, index, name);
    let value = info.value + amount;
    if !value.is_finite() {
        return;
    }
    info.value = value;
    w.script_vars.flag_info.insert((kind, index, name.to_owned()), info);
}

/// Daily: flags whose lifetime ended go, and so do resistance targets that ran out.
pub fn tick_value_flags(w: &mut World) {
    if !w.script_vars.flag_info.is_empty() {
        let day = w.day;
        let lapsed: Vec<(u8, u32, String)> =
            w.script_vars.flag_info.iter().filter(|(_, f)| f.expires.is_some_and(|end| end <= day)).map(|(k, _)| k.clone()).collect();
        for key in lapsed {
            match key.0 {
                COUNTRY => {
                    if let Some(set) = w.script_vars.flags.get_mut(key.1 as usize) {
                        set.remove(&key.2);
                    }
                }
                _ => {
                    if let Some(set) = w.script_vars.state_flags.get_mut(key.1 as usize) {
                        set.remove(&key.2);
                    }
                }
            }
            w.script_vars.flag_info.remove(&key);
        }
    }
    let day = w.day;
    w.occupation.resistance_mods.retain(|m| m.expires > day);
}

/// `add_victory_points`: a negative total below zero is held at zero.
pub fn add_victory_points(w: &mut World, province: u32, value: i32) {
    let Some(&base_vp) = w.st.vp.get(province as usize) else {
        return;
    };
    let total =
        aoww_types::cast::to_i32((i64::from(aoww_world::vp_of(w, province as usize)) + i64::from(value)).clamp(0, i64::from(i32::MAX)));
    let added = total - base_vp;
    let vp_extra = &mut split_country_books(w).0.countries.vp_extra;
    match vp_extra.binary_search_by_key(&province, |&(p, _)| p) {
        Ok(i) if added == 0 => {
            vp_extra.remove(i);
        }
        Ok(i) => {
            if let Some(slot) = vp_extra.get_mut(i) {
                slot.1 = added;
            }
        }
        Err(i) if added != 0 => vp_extra.insert(i, (province, added)),
        Err(_) => {}
    }
}

/// `clear = yes` removes only the matching state/kind/country pair and does
/// not insert a replacement. NONE is an exact pair component for removal.
pub fn add_resistance_rule(w: &mut World, rule: ResistanceRule, clear: bool) {
    if clear {
        w.occupation.resistance_rules.retain(|r| r != &rule);
        return;
    }
    w.occupation.resistance_rules.retain(|r| r != &rule);
    w.occupation.resistance_rules.push(rule);
}

/// Hundredths of a point added to a state's resistance target by script, for the given original
/// owner and controller.
pub fn resistance_mod_total(w: &World, state: usize, occupied: u16, occupier: u16) -> i32 {
    aoww_types::cast::to_i32(
        w.occupation
            .resistance_mods
            .iter()
            .filter(|m| {
                m.state as usize == state
                    && m.expires > w.day
                    && (m.occupied == NONE || m.occupied == occupied)
                    && (m.occupier == NONE || m.occupier == occupier)
            })
            .map(|m| i64::from(m.amount))
            .sum::<i64>()
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)),
    )
}
