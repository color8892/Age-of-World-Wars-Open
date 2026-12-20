//! Faction scientists lent to a specific foreign project, preserving donor ownership.

use crate::{CommandError, LandHost};
use aoww_types::CountryId;
use aoww_world::World;
pub use aoww_world::state::supportive_scientists::SupportScientist;
use std::collections::{BTreeMap, BTreeSet};

pub fn scientist_support(w: &World, scientist: usize) -> Option<&SupportScientist> {
    let scientist = u32::try_from(scientist).ok()?;
    w.strategic
        .special_projects
        .sp_support
        .binary_search_by_key(&scientist, |s| s.scientist)
        .ok()
        .and_then(|i| w.strategic.special_projects.sp_support.get(i))
}

pub fn supportive_binding_active(w: &World, host: &dyn LandHost, s: &SupportScientist) -> bool {
    let donor = host.scientist_country(w, s.scientist as usize);
    let Some(scientist) = w.strategic.special_projects.sp_scientists.get(s.scientist as usize) else {
        return false;
    };
    !scientist.removed
        && donor == s.donor
        && donor != s.host
        && w.alive.get(donor as usize) == Some(&true)
        && w.alive.get(s.host as usize) == Some(&true)
        && host.same_faction(w, CountryId(donor), CountryId(s.host))
        && !w.wars.at_war(donor, s.host)
        && host.scientist_facility(w, s.scientist as usize).is_none()
        && w.strategic.special_projects.sp_facilities.iter().any(|f| {
            f.province == s.facility
                && f.country == s.host
                && w.controller.get(f.province as usize) == Some(&CountryId(s.host))
                && f.project == Some(s.project)
                && host.scientist_level(w, s.scientist as usize, f.specialization) > 0
        })
}

pub fn supportive_scientists_for_project<'w>(w: &'w World, host: &dyn LandHost, facility: u32, project: u16) -> Vec<&'w SupportScientist> {
    w.strategic
        .special_projects
        .sp_support
        .iter()
        .filter(|s| s.facility == facility && s.project == project && supportive_binding_active(w, host, s))
        .collect()
}

pub fn support_scientist_check(
    w: &World,
    host: &dyn LandHost,
    country: CountryId,
    scientist: u32,
    facility: Option<u32>,
) -> Result<(), CommandError> {
    let s = w.strategic.special_projects.sp_scientists.get(scientist as usize).ok_or(CommandError::invalid("unknown scientist"))?;
    if s.removed || host.scientist_country(w, scientist as usize) != country || w.alive.get(country.index()) != Some(&true) {
        return Err(CommandError::forbidden("scientist is not owned by this country"));
    }
    let Some(province) = facility else {
        return scientist_support(w, scientist as usize)
            .map(|_| ())
            .ok_or(CommandError::forbidden("scientist is not supporting a project"));
    };
    if scientist_support(w, scientist as usize).is_some()
        || host.scientist_facility(w, scientist as usize).is_some()
        || s.injured_until > w.day
    {
        return Err(CommandError::conflict("scientist is busy or injured"));
    }
    let f = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .find(|f| f.province == province)
        .ok_or_else(|| CommandError::not_found("facility not found"))?;
    if f.country == country
        || !host.same_faction(w, country, CountryId(f.country))
        || w.wars.at_war(country.raw(), f.country)
        || w.alive.get(f.country as usize) != Some(&true)
        || w.controller.get(province as usize) != Some(&CountryId(f.country))
    {
        return Err(CommandError::forbidden("support requires a foreign faction member's facility"));
    }
    let Some(project) = f.project else {
        return Err(CommandError::forbidden("facility has no active project"));
    };
    if host.scientist_level(w, scientist as usize, f.specialization) == 0 {
        return Err(CommandError::forbidden("scientist lacks this specialization"));
    }
    if supportive_scientists_for_project(w, host, province, project).len() >= w.st.defines.sp_supportive_limit as usize {
        return Err(CommandError::forbidden("support slots are full"));
    }
    Ok(())
}

pub fn supportive_project_speed(w: &World, host: &dyn LandHost, facility: u32, project: u16) -> f64 {
    supportive_scientists_for_project(w, host, facility, project)
        .into_iter()
        .map(|entry| {
            let s = entry.scientist as usize;
            let injury = if w.strategic.special_projects.sp_scientists.get(s).is_some_and(|sc| sc.injured_until > w.day) {
                w.st.defines.sp_injured_factor as f64
            } else {
                1.0
            };
            (1.0 + host.scientist_project_speed(w, s, project)).max(0.0) * injury * w.st.defines.sp_supportive_fraction as f64
        })
        .sum()
}

pub fn supportive_faction_sharing(w: &World, host: &dyn LandHost, country: CountryId) -> f64 {
    let count = w
        .strategic
        .special_projects
        .sp_support
        .iter()
        .filter(|s| host.same_faction(w, country, CountryId(s.host)) && supportive_binding_active(w, host, s))
        .count();
    count as f64 * w.st.defines.sp_supportive_sharing as f64
}

pub fn reconcile_supportive_scientists(w: &mut World, host: &dyn LandHost) {
    let retained: Vec<_> =
        w.strategic.special_projects.sp_support.iter().filter(|s| supportive_binding_active(w, host, s)).cloned().collect();
    w.strategic.special_projects.keep_support_bindings(retained);
}

pub fn can_support_faction_specialization(w: &World, host: &dyn LandHost, country: CountryId, specialization: u8) -> bool {
    w.strategic.special_projects.sp_facilities.iter().any(|f| {
        f.country != country
            && host.same_faction(w, country, CountryId(f.country))
            && w.alive.get(country.index()) == Some(&true)
            && w.alive.get(f.country as usize) == Some(&true)
            && !w.wars.at_war(country.raw(), f.country)
            && w.controller.get(f.province as usize) == Some(&CountryId(f.country))
            && f.specialization == specialization
            && f.project.is_some_and(|project| {
                supportive_scientists_for_project(w, host, f.province, project).len() < w.st.defines.sp_supportive_limit as usize
            })
    })
}

pub fn support_scientist(
    w: &mut World,
    host: &dyn LandHost,
    country: CountryId,
    scientist: u32,
    facility: Option<u32>,
) -> Result<(), CommandError> {
    support_scientist_check(w, host, country, scientist, facility)?;
    if let Some(province) = facility {
        reconcile_supportive_scientists(w, host);
        let f = w
            .strategic
            .special_projects
            .sp_facilities
            .iter()
            .find(|f| f.province == province)
            .ok_or_else(|| CommandError::not_found("facility not found"))?;
        let project = f.project.ok_or(CommandError::forbidden("facility has no active project"))?;
        let entry = SupportScientist { scientist, facility: province, donor: country.raw(), host: f.country, project };
        w.strategic.special_projects.bind_support_scientist(entry);
    } else {
        w.strategic.special_projects.unbind_support_scientist(scientist);
    }
    Ok(())
}

pub fn supportive_completion_xp(w: &World, host: &dyn LandHost, facility: u32, project: u16) -> Vec<(usize, f64)> {
    supportive_scientists_for_project(w, host, facility, project)
        .into_iter()
        .filter_map(|entry| {
            let scientist = entry.scientist as usize;
            let injury = if w.strategic.special_projects.sp_scientists.get(scientist).is_some_and(|sc| sc.injured_until > w.day) {
                w.st.defines.sp_injured_factor as f64
            } else {
                1.0
            };
            let xp = w.st.defines.sp_completion_xp as f64 * w.st.defines.sp_supportive_fraction as f64 * injury;
            (xp > 0.0).then_some((scientist, xp))
        })
        .collect()
}

pub fn share_supportive_iteration(w: &mut World, host: &dyn LandHost, facility: u32, project: u16, gain: i64) {
    let donors: BTreeSet<u16> = supportive_scientists_for_project(w, host, facility, project).into_iter().map(|s| s.donor).collect();
    let gain = aoww_types::cast::f64_to_i64((gain as f64 * f64::from(w.st.defines.sp_supportive_progress)).round());
    for country in donors {
        if host.special_project_completed(w, CountryId(country), project) {
            continue;
        }
        host.add_special_project_progress(w, CountryId(country), project, gain);
    }
}

pub fn supportive_tech_sharing(w: &World, host: &dyn LandHost, country: CountryId, tech: u16) -> f64 {
    if !host.is_in_faction(w, country)
        || !(0..aoww_types::cast::to_u16(w.st.n_countries)).any(|other| {
            other != country
                && w.alive.get(other as usize) == Some(&true)
                && host.same_faction(w, country, CountryId(other))
                && !w.wars.at_war(country.raw(), other)
                && w.research.researched.get(other as usize).and_then(|r| r.get(tech as usize)) == Some(&true)
        })
    {
        return 0.0;
    }
    supportive_faction_sharing(w, host, country)
}

/// Whether the supportive scientist bindings a save restored are sorted, point at live scientists
/// and facilities, and stay within the per-project limit. Core reads and writes
/// `strategic.special_projects.sp_support` in its save sections; this only checks them.
pub fn supportive_scientists_valid(w: &World, host: &dyn LandHost) -> bool {
    let mut counts = BTreeMap::<(u32, u16), u32>::new();
    w.strategic.special_projects.sp_support.windows(2).all(|pair| matches!(pair, [a, b] if a.scientist < b.scientist))
        && w.strategic.special_projects.sp_support.iter().all(|s| {
            (s.donor as usize) < w.st.n_countries
                && (s.host as usize) < w.st.n_countries
                && s.donor != s.host
                && (s.project as usize) < w.st.special_projects.projects.len()
                && w.strategic.special_projects.sp_scientists.get(s.scientist as usize).is_some_and(|sc| !sc.removed)
                && host.scientist_facility(w, s.scientist as usize).is_none()
                && w.strategic.special_projects.sp_facilities.iter().any(|f| {
                    f.province == s.facility
                        && w.st.special_projects.projects.get(s.project as usize).is_some_and(|p| f.specialization == p.specialization)
                })
                && {
                    let count = counts.entry((s.facility, s.project)).or_default();
                    *count += 1;
                    *count <= w.st.defines.sp_supportive_limit
                }
        })
}
