//! Initial army placement and template numbering.
use crate::deployment::starting_division;
use aoww_data::history_oob::{OobCountry, OobTemplate};
use aoww_types::CountryId;
use aoww_world::{
    NONE,
    state::division_template::{DEFAULT_TEMPLATES, DivisionTemplate},
    types::{Division, DivisionKind, FULL},
};

pub struct StartingArmies<'a> {
    pub countries: usize,
    pub controller: &'a [CountryId],
    pub land: &'a [bool],
    pub vp: &'a [i32],
    pub pixels: &'a [u32],
    pub per_country: &'a [(i64, i64, i64)],
    pub major: &'a [bool],
    pub div_scale: f64,
    pub oob: &'a dyn Fn(usize) -> Option<&'a OobCountry>,
    pub armor_researched: &'a dyn Fn(usize) -> bool,
    pub template: &'a dyn Fn(&OobTemplate, u32) -> DivisionTemplate,
}

/// Divisions a country fields for its economy and population; twice this is
/// its recruitment cap.
fn army_size(mil: i64, civ: i64, manpower: i64, scale: f64) -> usize {
    aoww_types::cast::f64_to_usize(((4 + mil * 2 + civ / 2 + manpower / 1_500_000) as f64 * scale).round().max(1.0))
}

/// The starting divisions, spread over each country's most valuable
/// provinces: a country with a starting army file fields its own templates
/// (returned, to follow the four default ones) and divisions, thinned or
/// repeated by `div_scale`; the others get an estimate sized by their
/// economy. Also the next free division id.
pub fn divisions(inputs: StartingArmies<'_>) -> (Vec<Division>, u32, Vec<Vec<DivisionTemplate>>) {
    let StartingArmies { countries: nc, controller, land, vp, pixels, per_country, major, div_scale, oob, armor_researched, template } =
        inputs;
    let mut owned: Vec<Vec<u32>> = vec![Vec::new(); nc];
    for (p, &c) in controller.iter().enumerate() {
        if c != NONE
            && land.get(p) == Some(&true)
            && let Some(bucket) = owned.get_mut(c.index())
        {
            bucket.push(aoww_types::cast::to_u32(p));
        }
    }
    let mut divisions = Vec::new();
    let mut next_div_id = 0u32;
    // Countries with a starting army file field its templates (after the
    // four default ones) and divisions; the others get an estimate.
    let mut oob_templates: Vec<Vec<DivisionTemplate>> = vec![Vec::new(); nc];
    for c in 0..nc {
        let Some(list) = owned.get_mut(c).filter(|l| !l.is_empty()) else {
            continue;
        };
        list.sort_unstable_by_key(|&p| {
            (
                std::cmp::Reverse(vp.get(p as usize).copied().unwrap_or(0)),
                std::cmp::Reverse(pixels.get(p as usize).copied().unwrap_or(0)),
                p,
            )
        });
        if let Some(oob) = oob(c) {
            let first_id = DEFAULT_TEMPLATES as usize;
            let country_oob_templates: Vec<DivisionTemplate> =
                oob.templates.iter().enumerate().map(|(i, t)| template(t, aoww_types::cast::to_u32(first_id + i))).collect();
            let by_name: std::collections::HashMap<&str, usize> =
                oob.templates.iter().enumerate().map(|(i, t)| (t.name.as_str(), i)).collect();
            // `div_scale` thins or repeats the list evenly.
            let n_oob = oob.divisions.len();
            let count = aoww_types::cast::f64_to_usize((n_oob as f64 * div_scale).round()).max(1);
            for i in 0..count {
                let Some(od) = oob.divisions.get(i * n_oob / count) else { continue };
                let Some(&t) = by_name.get(od.template_name.as_str()) else { continue };
                let p = od.location as usize;
                let Some(&fallback_loc) = list.get(i % list.len()) else { continue };
                let loc = if land.get(p).copied().unwrap_or(false)
                    && controller.get(p).copied() == Some(aoww_types::CountryId(aoww_types::cast::to_u16(c)))
                {
                    aoww_types::cast::to_u32(p)
                } else {
                    fallback_loc
                };
                let Some(tmpl) = country_oob_templates.get(t) else { continue };
                divisions.push(starting_division(
                    next_div_id,
                    CountryId(aoww_types::cast::to_u16(c)),
                    loc,
                    aoww_types::cast::f32_to_i32(FULL as f32 * if od.equipment.is_finite() { od.equipment.clamp(0.1, 1.0) } else { 0.1 }),
                    tmpl.kind,
                    aoww_types::cast::to_u8((first_id + t).min(u8::MAX as usize)),
                ));
                next_div_id += 1;
            }
            if let Some(slot) = oob_templates.get_mut(c) {
                *slot = country_oob_templates;
            }
            continue;
        }
        let (mil, civ, mp) = per_country.get(c).copied().unwrap_or((0, 0, 0));
        let count = army_size(mil, civ, mp, div_scale);
        let has_tanks = armor_researched(c);
        let is_maj = major.get(c).copied().unwrap_or(false);
        for i in 0..count {
            let (kind, template_id) = if (is_maj || has_tanks) && (i % 6 == 0) {
                (DivisionKind::Armor, 2)
            } else if (is_maj && i % 10 == 1) || (i % 8 == 1) {
                (DivisionKind::Cavalry, 1)
            } else {
                (DivisionKind::Infantry, 0)
            };
            let Some(&loc) = list.get(i % list.len()) else { continue };
            divisions.push(starting_division(next_div_id, CountryId(aoww_types::cast::to_u16(c)), loc, FULL, kind, template_id));
            next_div_id += 1;
        }
    }
    (divisions, next_div_id, oob_templates)
}

#[cfg(test)]
#[path = "starting_armies_tests.rs"]
mod tests;
