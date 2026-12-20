use aoww_country::pools::ConscriptionLaw;

/// History takes precedence over the country's fallback law.
pub fn starting_law(ideas: &[String], fallback: Option<ConscriptionLaw>) -> ConscriptionLaw {
    ideas.iter().find_map(|idea| ConscriptionLaw::from_id(idea)).or(fallback).unwrap_or(ConscriptionLaw::LimitedConscription)
}

use crate::start_tables::StartTables;
use aoww_world::NONE;
/// Starting fighters and CAS aircraft. `mil` is the country's military
/// factories, used to size small countries.
pub fn aircraft(tables: &StartTables, tag: &str, major: bool, mil: i64) -> (i32, i32) {
    if let Some(v) = tables.get(tag).and_then(|t| t.aircraft) {
        return v;
    }
    if major {
        (300, 150)
    } else if mil > 0 {
        (aoww_types::cast::to_i32((mil * 8).min(150)), aoww_types::cast::to_i32((mil * 4).min(80)))
    } else {
        (0, 0)
    }
}

/// Fuel stockpile capacity and starting amount.
pub fn fuel(tables: &StartTables, tag: &str, major: bool) -> (i64, i64) {
    tables.get(tag).and_then(|t| t.fuel).unwrap_or(if major { (400_000, 200_000) } else { (200_000, 100_000) })
}

/// Starting surface ships, submarines and convoys. Minor countries get ships
/// from their dockyards and at least the convoys their history file names.
pub fn fleet(tables: &StartTables, tag: &str, major: bool, dockyards: i32, history_convoys: i32) -> (i32, i32, i32) {
    if let Some(v) = tables.get(tag).and_then(|t| t.fleet) {
        return v;
    }
    if major {
        (20, 15, 100)
    } else if dockyards > 0 || history_convoys > 0 {
        (dockyards * 2, dockyards, history_convoys.max(dockyards * 10))
    } else {
        (0, 0, history_convoys)
    }
}

/// The seven largest economies are the "majors".
pub fn majors(per_country: &[(i64, i64, i64)]) -> Vec<bool> {
    let nc = per_country.len();
    let mut by_size: Vec<usize> = (0..nc).collect();
    by_size.sort_by_key(|&c| {
        let sum = per_country.get(c).map_or(0, |p| p.0 + p.1);
        (std::cmp::Reverse(sum), c)
    });
    let mut major = vec![false; nc];
    for &c in by_size.iter().take(7) {
        if let Some(slot) = major.get_mut(c) {
            *slot = true;
        }
    }
    major
}
/// Each country's capital (its owned province with the most victory points)
/// and the victory points it holds.
pub fn capitals(controller: &[aoww_types::CountryId], vp: &[i32], nc: usize) -> (Vec<u32>, Vec<i32>) {
    let mut capital = vec![u32::MAX; nc];
    let mut best = vec![i32::MIN; nc];
    let mut start_vp = vec![0i32; nc];
    for (p, (&c, &p_vp)) in controller.iter().zip(vp.iter()).enumerate() {
        if c != NONE {
            if let Some(slot) = start_vp.get_mut(c.index()) {
                *slot += p_vp;
            }
            if let Some(b) = best.get_mut(c.index())
                && p_vp > *b
            {
                *b = p_vp;
                if let Some(cap) = capital.get_mut(c.index()) {
                    *cap = aoww_types::cast::to_u32(p);
                }
            }
        }
    }
    (capital, start_vp)
}

#[cfg(test)]
#[path = "initialization_tests.rs"]
mod tests;
