//! Division template locks (v141).

use crate::LandHost;
use aoww_save::Bin;
use aoww_types::CountryId;
use aoww_world::{FULL, World};

pub fn set_template_lock(w: &mut World, owner: CountryId, template_id: u32, locked: bool) {
    match (w.equipment.template_locks.binary_search(&(owner.raw(), template_id)), locked) {
        (Err(i), true) => w.equipment.template_locks.insert(i, (owner.raw(), template_id)),
        (Ok(i), false) => {
            w.equipment.template_locks.remove(i);
        }
        _ => {}
    }
}

pub fn set_country_template_lock(w: &mut World, owner: CountryId, locked: bool) {
    match (w.equipment.country_template_locks.binary_search(&owner.raw()), locked) {
        (Err(i), true) => w.equipment.country_template_locks.insert(i, owner.raw()),
        (Ok(i), false) => {
            w.equipment.country_template_locks.remove(i);
        }
        _ => {}
    }
}

pub fn delete_template_and_units(w: &mut World, host: &dyn LandHost, owner: CountryId, index: u8, disband: bool) -> bool {
    let c = owner.index();
    let Some((full, manpower)) = w
        .training_state
        .templates
        .get(c)
        .and_then(|ts| ts.get(index as usize))
        .map(|t| (t.equipment_costs_from(&w.st.unit_data), t.manpower_cost_from(&w.st.unit_data)))
    else {
        return false;
    };
    let ids: Vec<u32> = w.divisions.iter().filter(|d| d.owner == owner && d.template_id == index).map(|d| d.id).collect();
    if disband {
        for d in w.divisions.iter().filter(|d| ids.contains(&d.id)) {
            let missing = host.division_equipment_missing(w, d);
            if let Some(stock) = w.equipment.stock_row_mut(c) {
                for ((stock_k, &full_k), &missing_k) in stock.iter_mut().zip(&full).zip(&missing) {
                    let held = (full_k * d.strength.max(0) as i64 / FULL as i64 - missing_k).max(0);
                    *stock_k += held;
                }
            }
            if let Some(mp) = w.pools.manpower_mut(c) {
                *mp += manpower * d.strength.max(0) as i64 / FULL as i64;
            }
        }
    }
    w.divisions.retain(|d| !ids.contains(&d.id));
    w.training_state.drop_training_of_template(c, index);
    if w.occupation.garrison_template.get(c).copied() == Some(index) {
        w.occupation.clear_garrison_manpower(c);
    }
    host.reconcile_equipment_deficits(w);
    host.reconcile_named_divisions(w);
    let before = w.training_state.templates.get(c).map_or(0, Vec::len);
    let id = w.training_state.templates.get(c).and_then(|ts| ts.get(index as usize)).map_or(0, |t| t.id);
    let removed = host.apply_delete_template(w, owner, index);
    if removed.is_ok() && w.training_state.templates.get(c).map_or(0, Vec::len) < before {
        w.equipment.template_locks.retain(|&(o, t)| o != owner || t != id);
        true
    } else {
        false
    }
}

pub fn template_locked(w: &World, owner: CountryId, index: u8) -> bool {
    if w.equipment.country_template_locks.binary_search(&owner.raw()).is_ok() {
        return true;
    }
    let Some(t) = w.training_state.templates.get(owner.index()).and_then(|ts| ts.get(index as usize)) else { return false };
    w.equipment.template_locks.binary_search(&(owner.raw(), t.id)).is_ok()
}

pub fn state_template_locks(w: &mut World, b: &mut Bin) {
    b.vec(&mut w.equipment.template_locks);
    b.vec(&mut w.equipment.country_template_locks);
    let n = aoww_types::cast::to_u16(w.st.n_countries);
    if w.equipment.template_locks.windows(2).any(|p| matches!(p, [a, b] if a >= b))
        || w.equipment.template_locks.iter().any(|&(o, _)| o >= n)
        || w.equipment.country_template_locks.windows(2).any(|p| matches!(p, [a, b] if a >= b))
        || w.equipment.country_template_locks.iter().any(|&o| o >= n)
    {
        b.fail("invalid division template locks");
    }
}
