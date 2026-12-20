//! First-hour province totals, live division index and reserve membership.
//! All three use the post-landing roster. Later movement dirties the index
//! through the existing combat-phase flag.
use crate::batch_damage::BatchDamageCarry;
use crate::combat::{index_divisions_with_sea, occupancy_with_sea};
use crate::land_reserves::{fill_engaged, fill_land_reserve_previous_front};
use aoww_world::World;
use aoww_world::state::division_template::TemplateCombat;
use aoww_world::types::Division;
use std::collections::HashMap;

/// A living unit can keep its previous front. The engagement bit is
/// independent of strength. Preserve both rules after a roster swap.
fn reserve_rows(roster: &[Division], previous: &[(u32, u32)], front: &[u32], provinces: &mut Vec<u32>, engaged: &mut Vec<u8>) {
    if previous.is_empty() || front.is_empty() || !roster.is_sorted_by_key(|d| d.id) {
        fill_land_reserve_previous_front(roster, previous, provinces);
        fill_engaged(roster, front, engaged);
        return;
    }
    provinces.clear();
    engaged.clear();
    provinces.reserve(roster.len());
    engaged.reserve(roster.len());
    let mut assignments = previous.iter().peekable();
    let mut ids = front.iter().copied().peekable();
    for d in roster {
        while assignments.peek().is_some_and(|row| row.0 < d.id) {
            assignments.next();
        }
        while ids.peek().is_some_and(|&id| id < d.id) {
            ids.next();
        }
        provinces.push(assignments.peek().filter(|row| d.strength > 0 && row.0 == d.id).map_or(u32::MAX, |row| row.1));
        engaged.push(u8::from(ids.peek() == Some(&d.id)));
    }
}

/// The index skips dead and transported divisions. Occupancy retains the
/// original zero-strength count, so the two must use separate counters.
/// Returns true when the initial index is ready for the first battle.
pub fn prepare(
    world: &mut World,
    at_sea: &[bool],
    named: &HashMap<u32, TemplateCombat>,
    carry: &BatchDamageCarry,
    previous: &mut Vec<u32>,
    engaged: &mut Vec<u8>,
) -> bool {
    let n = world.controller.len();
    let divisions = &world.divisions;
    let count = divisions.len();
    let c = &mut world.combat;
    let has_front = c.front_len > 0;
    let mut totals = || {
        occupancy_with_sea(
            divisions,
            &world.countries.template_combat,
            named,
            at_sea,
            &mut c.prov_str,
            &mut c.prov_def,
            &mut c.prov_divs,
            &mut c.prov_entrench,
            &world.st.defines,
        );
    };
    let mut index = || {
        c.div_start.resize(n + 1, 0);
        c.div_list.resize(count, 0);
        c.div_fill.resize(n + 1, 0);
        if has_front {
            index_divisions_with_sea(divisions, at_sea, &mut c.div_start, &mut c.div_list, &mut c.div_fill);
        }
    };
    let mut reserves = || {
        reserve_rows(divisions, &world.army_command.land_reserve_front, &world.army_command.front_line, previous, engaged);
        c.dmg_org.clear();
        c.dmg_org.resize(count, 0);
        c.dmg_str.clear();
        c.dmg_str.resize(count, 0);
        carry.restore(divisions, &mut c.dmg_carry);
    };

    // No script callbacks or random draws. Each task writes its own arrays
    // and traverses the same immutable roster in the original slot order.
    if has_front && aoww_types::parallel::ROSTER_DIVISIONS.open(count) && rayon::current_num_threads() > 1 {
        rayon::join(totals, || rayon::join(index, reserves));
    } else {
        totals();
        index();
        reserves();
    }
    has_front
}
