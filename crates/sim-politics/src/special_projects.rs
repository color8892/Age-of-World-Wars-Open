//! Special projects in play (v143): facilities, scientists, breakthrough points, prototype
//! iterations with their rewards, captured facilities, and a separate AI that staffs facilities.
//! Data: `crate::special_projects`; numbers: `NProject`. See docs/scripting.md.
use super::{Arc, Bin, CommandError, CountryId, NONE, PoliticsHost, World, res, state_holder, state_of_province};
use crate::research_eligibility::refresh_technology_effects;
use crate::world_view::{SpecialProjectsMut, SpecialProjectsRead, split_special_projects};
use aoww_country::ai::{BuildingKind, Project};
pub use aoww_country::special_projects::{Facility, MILLI, PERCENT, POINT, ProjectFlag, Scientist};
use aoww_data::characters::{Character, ScientistRole};
use aoww_data::special_projects::{Cost, ScientistTrait};
use aoww_world::SpecialProjectState;
pub use aoww_world::state::special_projects::{ProjectState, SpCtx};

mod rewards_and_state;
pub use rewards_and_state::*;
use rewards_and_state::{capture_facility, finish_iteration};

/// Populate facilities and scientists in source order before historical scripts run.
pub fn initialize_special_projects(w: &mut World, states: &[aoww_data::world_data::StateDef]) {
    let (mut m, r) = split_special_projects(w);
    initialize_special_projects_in(&mut m, &r, states);
}

pub fn initialize_special_projects_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, states: &[aoww_data::world_data::StateDef]) {
    let sp = &r.st.special_projects;
    m.sp.sp_breakthrough = vec![vec![0; sp.specializations.len()]; r.st.n_countries];
    for state in states {
        for (province, building) in &state.facilities {
            let Some(specialization) = sp.facility_specialization(building) else { continue };
            let country = r.controller.get(*province as usize).copied().unwrap_or(CountryId(NONE));
            m.sp.sp_facilities.push(Facility { province: *province, specialization, country: country.raw(), ..Default::default() });
        }
    }
    for c in 0..r.st.n_countries {
        let ids: Vec<String> = r.people.characters.get(c).into_iter().flat_map(|v| v.iter().cloned()).collect();
        for id in ids {
            let Some(&ch) = r.people.character_data.by_id.get(&id) else { continue };
            if let Some(role) = r.people.character_data.characters.get(ch as usize).and_then(|c| c.scientist.clone()) {
                add_scientist_record_in(m, r, ch, &role, 0, None);
            }
        }
    }
}

/// Whole breakthrough points of `spec`.
pub fn breakthrough_points(w: &World, c: u16, spec: u8) -> f64 {
    w.strategic
        .special_projects
        .sp_breakthrough
        .get(c as usize)
        .and_then(|v| v.get(spec as usize))
        .map_or(0.0, |&p| p as f64 / POINT as f64)
}

pub fn project_state(w: &World, c: u16, p: u16) -> Option<&ProjectState> {
    project_slot(w, c, p).ok().and_then(|i| w.strategic.special_projects.sp_projects.get(i))
}

pub fn special_project_completed(w: &World, c: u16, p: u16) -> bool {
    project_state(w, c, p).is_some_and(|s| s.completed)
}

/// The country whose recruits include this scientist (`NONE` when none does).
pub fn scientist_country(w: &World, host: &dyn PoliticsHost, s: usize) -> u16 {
    w.strategic.special_projects.sp_scientists.get(s).map_or(NONE, |x| host.character_country(w, x.character))
}

/// The facility a scientist works in.
pub fn scientist_facility(w: &World, s: usize) -> Option<usize> {
    w.strategic.special_projects.sp_facilities.iter().position(|f| f.scientist == Some(aoww_types::cast::to_u32(s)))
}

pub fn scientist_level(w: &World, s: usize, spec: u8) -> u8 {
    w.strategic.special_projects.sp_scientists.get(s).and_then(|x| x.levels.get(spec as usize)).copied().unwrap_or(0)
}

/// The data's base cost plus its per-controlled-building escalation, recalculated as
/// facilities are completed or captured. Shared by queue execution and its UI progress.
pub fn construction_project_cost(w: &World, c: u16, project: &Project) -> i64 {
    if project.kind.reactor_index().is_some() {
        let cost = w.st.buildings.defs.get(project.kind.vanilla_id()).map_or(project.kind.cost(), |def| def.base_cost as i64).max(1);
        if project.repair {
            let fraction = w
                .strategic
                .nuclear_reactors
                .iter()
                .find(|r| r.state == project.state && Some(r.kind) == project.kind.reactor_index())
                .map_or(0, |r| if r.damaged > 0 { 1000 } else { r.damage_fraction }) as i64;
            return (cost.saturating_mul(fraction).saturating_add(1999) / 2000).max(1);
        }
        return cost;
    }
    if project.is_conversion() {
        let m = w.countries.country_mods.get(c as usize).copied().unwrap_or_default();
        let factor =
            if project.kind == BuildingKind::MilitaryFactory { m.conversion_cost_civ_to_mil } else { m.conversion_cost_mil_to_civ };
        return aoww_types::cast::f64_to_i64(((project.cost() as f64) * (1.0 + f64::from(factor)).max(0.0)).round().max(1.0));
    }
    if !project.kind.is_facility() {
        return project.cost();
    }
    let id = project.kind.vanilla_id();
    let def = w.st.buildings.defs.get(id);
    let spec = w.st.special_projects.facility_specialization(id);
    let count = aoww_types::cast::to_i64(
        w.strategic
            .special_projects
            .sp_facilities
            .iter()
            .filter(|f| Some(f.specialization) == spec && w.controller.get(f.province as usize) == Some(&aoww_types::CountryId(c)))
            .count(),
    );
    let base = def.map_or(project.kind.cost(), |d| d.base_cost as i64);
    if project.repair {
        return w
            .strategic
            .special_projects
            .sp_facilities
            .iter()
            .find(|f| f.province == project.province && Some(f.specialization) == spec)
            .map_or(1, |f| {
                aoww_types::cast::f64_to_i64(
                    ((base as f64 * f.damage as f64 / 1000.0 / 2.0) / (1.0 + f.repair_speed_modifier as f64 / 1000.0).max(0.01))
                        .ceil()
                        .max(1.0),
                )
            });
    }
    let extra = def
        .map_or(if project.kind == BuildingKind::NuclearFacility { 5_000 } else { 6_000 }, |d| d.per_controlled_building_extra_cost as i64);
    base.saturating_add(extra.saturating_mul(count)).max(1)
}

/// Whether `c` may start project `p` in facility `f`, and the breakthrough points it costs.
pub fn special_project_start_check(w: &World, host: &dyn PoliticsHost, c: u16, f: usize, p: u16) -> Result<Vec<(u8, i64)>, CommandError> {
    if w.alive.get(c as usize) != Some(&true) {
        return Err(CommandError::Invalid("invalid or inactive owner".into()));
    }
    let sp = &w.st.special_projects;
    let def = sp.projects.get(p as usize).ok_or_else(|| CommandError::invalid("no such project"))?;
    let fac = w.strategic.special_projects.sp_facilities.get(f).ok_or_else(|| CommandError::invalid("no such facility"))?;
    if fac.country != c || w.controller.get(fac.province as usize) != Some(&aoww_types::CountryId(c)) {
        return Err(CommandError::Forbidden("not your facility".into()));
    }
    if fac.specialization != def.specialization {
        return Err(CommandError::Invalid("wrong specialization".into()));
    }
    if fac.damage > 0 {
        return Err(CommandError::Forbidden("facility damaged".into()));
    }
    let s = fac.scientist.ok_or(CommandError::Forbidden("no scientist".into()))? as usize;
    if w.strategic.special_projects.sp_scientists.get(s).is_none_or(|s| s.removed) || scientist_country(w, host, s) != c {
        return Err(CommandError::Forbidden("no scientist".into()));
    }
    if scientist_level(w, s, def.specialization) == 0 {
        return Err(CommandError::Forbidden("scientist lacks specialization".into()));
    }
    if w.strategic.special_projects.sp_scientists.get(s).is_some_and(|sci| sci.injured_until > w.day) {
        return Err(CommandError::Forbidden("scientist injured".into()));
    }
    if fac.project.is_some() {
        return Err(CommandError::Forbidden("facility busy".into()));
    }
    if special_project_completed(w, c, p) {
        return Err(CommandError::forbidden("already completed"));
    }
    if special_project_active(w, c, p) {
        return Err(CommandError::forbidden("already being researched"));
    }
    if !def.parents.iter().all(|&q| special_project_completed(w, c, q)) {
        return Err(CommandError::Invalid("parent projects missing".into()));
    }
    if def.allowed.as_ref().is_some_and(|t| host.script_trigger(w, t, CountryId(c)) != Some(true)) {
        return Err(CommandError::Forbidden("not allowed".into()));
    }
    for t in [&def.visible, &def.available].into_iter().flatten() {
        if host.sp_trigger(w, t, sp_context(w, c, p, Some(f))) != Some(true) {
            return Err(CommandError::Forbidden("not available".into()));
        }
    }
    if project_state(w, c, p).is_some_and(|s| s.paid) {
        return Ok(Vec::new());
    }
    let mut cost = Vec::new();
    for (s, value) in &def.breakthrough_cost {
        let points = match value {
            Cost::Fixed(v) => *v,
            Cost::Scripted(script) => host.script_weight(w, script, CountryId(c)),
        }
        .max(0.0);
        let need = aoww_types::cast::f64_to_i64((points * POINT as f64).round());
        if w.strategic.special_projects.sp_breakthrough.get(c as usize).and_then(|r| r.get(*s as usize)).is_none_or(|&points| points < need)
        {
            return Err(CommandError::forbidden("not enough breakthrough points"));
        }
        cost.push((*s, need));
    }
    Ok(cost)
}

pub fn assign_scientist_check(w: &World, host: &dyn PoliticsHost, c: u16, f: usize, s: Option<u32>) -> Result<(), CommandError> {
    if w.alive.get(c as usize) != Some(&true) {
        return Err(CommandError::Invalid("invalid or inactive owner".into()));
    }
    let fac = w.strategic.special_projects.sp_facilities.get(f).ok_or_else(|| CommandError::invalid("no such facility"))?;
    if fac.country != c || w.controller.get(fac.province as usize) != Some(&aoww_types::CountryId(c)) {
        return Err(CommandError::Forbidden("not your facility".into()));
    }
    if let Some(s) = s {
        let s = s as usize;
        if w.strategic.special_projects.sp_scientists.get(s).is_none_or(|x| x.removed) || scientist_country(w, host, s) != c {
            return Err(CommandError::Forbidden("scientist unavailable or not owned".into()));
        }
        if scientist_facility(w, s).is_some() || host.has_scientist_support(w, s) {
            return Err(CommandError::forbidden("scientist already assigned"));
        }
        if w.st.special_projects.specializations.get(fac.specialization as usize).is_none() {
            return Err(CommandError::Invalid("unknown facility specialization".into()));
        }
    } else if fac.project.is_some() {
        return Err(CommandError::Forbidden("facility has an active project".into()));
    }
    Ok(())
}

/// `RECRUIT_SCIENTIST_COST` political power by how many scientists sit idle.
pub fn scientist_recruit_cost(w: &World, host: &dyn PoliticsHost, c: u16) -> f64 {
    let idle = w
        .strategic
        .special_projects
        .sp_scientists
        .iter()
        .enumerate()
        .filter(|&(s, sci)| {
            !sci.removed && scientist_country(w, host, s) == c && scientist_facility(w, s).is_none() && !host.has_scientist_support(w, s)
        })
        .count();
    let costs = &w.st.defines.sp_recruit_cost;
    costs.get(idle.min(costs.len().saturating_sub(1))).copied().unwrap_or(0.0) as f64
}

pub fn sp_context(w: &World, c: u16, p: u16, facility: Option<usize>) -> SpCtx {
    let fac = facility.and_then(|f| w.strategic.special_projects.sp_facilities.get(f));
    SpCtx {
        country: c,
        project: p,
        facility: facility.map(|f| aoww_types::cast::to_u32(f)),
        scientist: fac.and_then(|f| f.scientist),
        state: fac.and_then(|f| state_of_province(w, f.province)),
    }
}

/// The daily step: breakthrough progress from research (`BREAKTHROUGH_DAILY_TECHNOLOGY_GAIN`
/// per research slot on a technology of the specialization), facilities changing hands,
/// basic research (`SCIENTIST_BASIC_RESEARCH_DAILY_XP_GAIN` and
/// `BREAKTHROUGH_DAILY_SCIENTIST_SKILL_GAIN` per skill level) and project days.
pub fn tick_special_projects(w: &mut World, host: &dyn PoliticsHost) {
    host.reconcile_supportive_scientists(w);
    let sp = w.st.special_projects.clone();
    if sp.specializations.is_empty() {
        return;
    }
    let d = w.st.defines.clone();
    let tech_gain = aoww_types::cast::f32_to_i64(d.sp_breakthrough_tech_gain);
    for c in 0..w.st.n_countries {
        if !w.alive.get(c).copied().unwrap_or(false) {
            continue;
        }
        let mut add = vec![0i64; sp.specializations.len()];
        if let Some(spec) = sp.specialization("specialization_nuclear") {
            let levels: u32 = w
                .strategic
                .nuclear_reactors
                .iter()
                .filter(|r| state_holder(w, r.state as usize) == aoww_types::cast::to_u16(c))
                .map(|r| r.working() as u32)
                .sum();
            if let Some(slot) = add.get_mut(spec as usize) {
                *slot += aoww_types::cast::f64_to_i64((levels as f64 * d.sp_breakthrough_reactor_gain as f64).round());
            }
        }
        if let Some(slots) = w.research.current_research.get(c) {
            for &(t, _, _) in slots.iter().flatten() {
                let mask = sp.tech_specializations.get(t as usize).copied().unwrap_or(0);
                for (s, a) in add.iter_mut().enumerate() {
                    if mask & (1 << s) != 0 {
                        *a += tech_gain;
                    }
                }
            }
        }
        if add.iter().any(|&a| a > 0) {
            add_daily_breakthrough_in(split_special_projects(w).0.sp, c, add);
        }
    }
    let facilities: Vec<(u32, u8)> = w.strategic.special_projects.sp_facilities.iter().map(|f| (f.province, f.specialization)).collect();
    let resources: Vec<((u32, u8), f64)> = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .map(|f| ((f.province, f.specialization), f.project.map_or(1.0, |p| project_resource_factor(w, host, f.country, p))))
        .collect();
    for (province, specialization) in facilities {
        let Some(f) =
            w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == province && f.specialization == specialization)
        else {
            continue;
        };
        let Some(fac) = w.strategic.special_projects.sp_facilities.get(f) else {
            continue;
        };
        let controller = w.controller.get(fac.province as usize).copied().unwrap_or(aoww_types::CountryId(NONE));
        if controller != fac.country {
            capture_facility(w, host, f, controller.raw());
            continue;
        }
        let (c, spec, project, damage) = (fac.country, fac.specialization, fac.project, fac.damage);
        if c == NONE || !w.alive.get(c as usize).copied().unwrap_or(false) {
            continue;
        }
        if damage > 0 {
            continue;
        }
        let Some(s) = fac.scientist.map(|s| s as usize) else { continue };
        if w.strategic.special_projects.sp_scientists.get(s).is_none_or(|x| x.removed) || scientist_country(w, host, s) != c {
            unstaff_facility_in(split_special_projects(w).0.sp, f);
            continue;
        }
        let injured = w.strategic.special_projects.sp_scientists.get(s).is_some_and(|sci| sci.injured_until > w.day);
        match project {
            None => {
                if injured {
                    continue;
                }
                add_scientist_xp(w, s, spec, d.sp_basic_research_xp as f64);
                let level = scientist_level(w, s, spec) as f64;
                let bonus = 1.0 + scientist_trait_sum(w, s, spec, |t| t.scientist_breakthrough_bonus_factor);
                add_breakthrough(w, c, Some(spec), d.sp_breakthrough_skill_gain as f64 * level * bonus / POINT as f64);
            }
            Some(p) => {
                if let Some((reward, option)) = project_state(w, c, p).and_then(|s| s.pending_output) {
                    let ctx = sp_context(w, c, p, Some(f));
                    if !apply_prototype_reward(w, host, ctx, reward, option as usize) {
                        continue;
                    }
                    if special_project_completed(w, c, p)
                        || w.strategic.special_projects.sp_facilities.get(f).is_none_or(|f| f.project != Some(p))
                    {
                        continue;
                    }
                }
                if project_state(w, c, p).is_some_and(|s| s.progress >= 100 * PERCENT) {
                    complete_special_project(w, host, c, p, Some(f), false);
                    continue;
                }
                let Some(def) = sp.projects.get(p as usize) else { continue };
                let Some(fac_ref) = w.strategic.special_projects.sp_facilities.get(f) else { continue };
                let mut speed = special_project_work_speed(w, host, fac_ref);
                let facility_factor = facility_supply_factor(w, fac_ref.province, s, spec)
                    * resources.iter().find(|(key, _)| *key == (province, specialization)).map_or(1.0, |(_, factor)| *factor);
                speed *= facility_factor;
                add_facility_days_in(split_special_projects(w).0.sp, f, aoww_types::cast::f64_to_i64((speed * MILLI).round()));
                let iteration = def.prototype_time.max(1) as i64 * aoww_types::cast::f64_to_i64(MILLI);
                while let Some(f) = take_iteration_in(split_special_projects(w).0.sp, (province, specialization), p, iteration) {
                    finish_iteration(w, host, f);
                    if project_state(w, c, p).is_some_and(|s| s.pending_output.is_some() || s.progress >= 100 * PERCENT) {
                        break;
                    }
                }
            }
        }
    }
    host.reconcile_supportive_scientists(w);
}

pub fn special_project_active(w: &World, c: u16, p: u16) -> bool {
    w.strategic.special_projects.sp_facilities.iter().any(|f| f.country == c && f.project == Some(p))
}

pub fn scientist_of_character(w: &World, ch: u32) -> Option<usize> {
    w.strategic.special_projects.sp_scientists.iter().position(|s| s.character == ch && !s.removed)
}

/// The scientist's speed bonus on a project of `spec`: its level's
/// `SCIENTIST_SKILL_LEVEL_SPEED_MODIFIER` plus its traits' `special_project_speed_factor`.
pub fn scientist_speed(w: &World, s: usize, spec: u8) -> f64 {
    let speeds = &w.st.defines.sp_level_speed;
    let level = (scientist_level(w, s, spec) as usize).min(speeds.len().saturating_sub(1));
    speeds.get(level).copied().unwrap_or(0.0) as f64 + scientist_trait_sum(w, s, spec, |t| t.special_project_speed_factor)
}

/// Adds breakthrough points (fractions are progress) to one specialization or all; never below 0.
pub fn add_breakthrough(w: &mut World, c: u16, spec: Option<u8>, points: f64) {
    let (mut m, r) = split_special_projects(w);
    add_breakthrough_in(&mut m, &r, c, spec, points);
}

pub fn add_breakthrough_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, c: u16, spec: Option<u8>, points: f64) {
    if !points.is_finite() {
        return;
    }
    let n = r.st.special_projects.specializations.len();
    let Some(row) = m.sp.sp_breakthrough.get_mut(c as usize) else { return };
    row.resize(n, 0);
    let add = aoww_types::cast::f64_to_i64((points * POINT as f64).round());
    for (s, v) in row.iter_mut().enumerate() {
        if spec.is_none_or(|x| x as usize == s) {
            *v = v.saturating_add(add).max(0);
        }
    }
}

fn project_slot(w: &World, c: u16, p: u16) -> Result<usize, usize> {
    project_slot_in(&w.strategic.special_projects, c, p)
}

fn project_slot_in(sp: &SpecialProjectState, c: u16, p: u16) -> Result<usize, usize> {
    sp.sp_projects.binary_search_by_key(&(c, p), |s| (s.country, s.project))
}

pub fn project_state_mut(w: &mut World, c: u16, p: u16) -> &mut ProjectState {
    project_state_mut_in(split_special_projects(w).0.sp, c, p)
}

/// The country's progress on a project, added in order when it has none yet.
pub fn project_state_mut_in(sp: &mut SpecialProjectState, c: u16, p: u16) -> &mut ProjectState {
    let i = match project_slot_in(sp, c, p) {
        Ok(i) => i,
        Err(i) => {
            sp.sp_projects.insert(i, ProjectState { country: c, project: p, ..Default::default() });
            i
        }
    };
    sp.sp_projects.get_mut(i).unwrap_or_else(|| unreachable!("slot {i} was just found or inserted"))
}

fn scientist_trait_sum(w: &World, s: usize, spec: u8, pick: fn(&ScientistTrait) -> f64) -> f64 {
    scientist_trait_sum_in(&w.strategic.special_projects, &w.st, s, spec, pick)
}

fn scientist_trait_sum_in(sp: &SpecialProjectState, st: &aoww_world::Static, s: usize, spec: u8, pick: fn(&ScientistTrait) -> f64) -> f64 {
    let traits = &st.special_projects.traits;
    sp.sp_scientists.get(s).map_or(0.0, |x| {
        x.traits
            .iter()
            .filter_map(|&t| traits.get(t as usize))
            .filter(|t| t.specializations.is_empty() || t.specializations.contains(&spec))
            .map(pick)
            .sum()
    })
}

/// Experience in a specialization, scaled by the scientist's `scientist_xp_gain_factor`;
/// each `SCIENTIST_SKILL_LEVEL_THRESHOLDS` step raises the level, up to the last.
pub fn add_scientist_xp(w: &mut World, s: usize, spec: u8, xp: f64) {
    let (mut m, r) = split_special_projects(w);
    add_scientist_xp_in(&mut m, &r, s, spec, xp);
}

pub fn add_scientist_xp_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, s: usize, spec: u8, xp: f64) {
    let factor = (1.0 + scientist_trait_sum_in(m.sp, r.st, s, spec, |t| t.scientist_xp_gain_factor)).max(0.0);
    let thresholds = &r.st.defines.sp_level_thresholds;
    let n = r.st.special_projects.specializations.len().max(spec as usize + 1);
    let Some(x) = m.sp.sp_scientists.get_mut(s) else { return };
    x.levels.resize(n, 0);
    x.xp.resize(n, 0);
    let k = spec as usize;
    let (Some(xp_slot), Some(lvl_slot)) = (x.xp.get_mut(k), x.levels.get_mut(k)) else { return };
    *xp_slot = (*xp_slot + aoww_types::cast::f64_to_i64((xp * factor * MILLI).round())).max(0);
    while let Some(&need) = thresholds.get(*lvl_slot as usize) {
        let need = aoww_types::cast::f64_to_i64(need as f64 * MILLI);
        if *xp_slot < need {
            break;
        }
        *xp_slot -= need;
        *lvl_slot += 1;
    }
    if *lvl_slot as usize >= thresholds.len() {
        *xp_slot = 0;
    }
}

pub fn add_scientist_level(w: &mut World, s: usize, spec: u8, levels: i64) {
    let (mut m, r) = split_special_projects(w);
    add_scientist_level_in(&mut m, &r, s, spec, levels);
}

pub fn add_scientist_level_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, s: usize, spec: u8, levels: i64) {
    let max = aoww_types::cast::to_i64(r.st.defines.sp_level_thresholds.len());
    let n = r.st.special_projects.specializations.len().max(spec as usize + 1);
    let Some(x) = m.sp.sp_scientists.get_mut(s) else { return };
    x.levels.resize(n, 0);
    x.xp.resize(n, 0);
    if let Some(lvl_slot) = x.levels.get_mut(spec as usize) {
        *lvl_slot = aoww_types::cast::to_u8((*lvl_slot as i64 + levels).clamp(0, max.min(i64::from(u8::MAX))));
    }
    if let Some(xp_slot) = x.xp.get_mut(spec as usize) {
        *xp_slot = 0;
    }
}

pub fn scientist_project_speed(w: &World, s: usize, project: u16) -> f64 {
    let sp = &w.st.special_projects;
    let Some(p) = sp.projects.get(project as usize) else { return 0.0 };
    let specialization = sp.specializations.get(p.specialization as usize);
    let extra: f64 = w
        .strategic
        .special_projects
        .sp_scientists
        .get(s)
        .into_iter()
        .flat_map(|s| &s.traits)
        .filter_map(|&t| sp.traits.get(t as usize))
        .filter(|t| t.specializations.is_empty() || t.specializations.contains(&p.specialization))
        .map(|t| {
            let spec = specialization.and_then(|id| t.speed_modifiers.get(&format!("{id}_speed_factor"))).copied().unwrap_or(0.0);
            spec + p.tags.iter().map(|tag| t.speed_modifiers.get(&format!("{tag}_speed_factor")).copied().unwrap_or(0.0)).sum::<f64>()
        })
        .sum();
    scientist_speed(w, s, p.specialization) + extra
}

/// A scientist record for a character with the role. Unlisted specializations start at
/// `default_level` (0 for the character files, 1 for generated scientists).
pub fn add_scientist_record(w: &mut World, ch: u32, role: &ScientistRole, default_level: u8, generated: Option<String>) -> usize {
    let (mut m, r) = split_special_projects(w);
    add_scientist_record_in(&mut m, &r, ch, role, default_level, generated)
}

pub fn add_scientist_record_in(
    m: &mut SpecialProjectsMut,
    r: &SpecialProjectsRead,
    ch: u32,
    role: &ScientistRole,
    default_level: u8,
    generated: Option<String>,
) -> usize {
    if let Some(s) = revive_scientist_in(m.sp, ch) {
        return s;
    }
    let sp = &r.st.special_projects;
    let mut levels = vec![default_level; sp.specializations.len()];
    for (k, level) in &role.skills {
        if let Some(i) = sp.specialization(k)
            && let Some(slot) = levels.get_mut(i as usize)
        {
            *slot = (*level).min(aoww_types::cast::to_u8(r.st.defines.sp_level_thresholds.len()));
        }
    }
    let traits = role.traits.iter().filter_map(|t| sp.trait_index.get(t).copied()).collect();
    let id = r.people.character_data.characters.get(ch as usize).map_or_else(String::new, |c| c.id.clone());
    m.sp.sp_scientists.push(Scientist { id, character: ch, xp: vec![0; levels.len()], levels, traits, generated, ..Default::default() });
    m.sp.sp_scientists.len() - 1
}

/// Brings back the character's scientist record, if it has one; returns its index.
pub fn revive_scientist_in(sp: &mut SpecialProjectState, ch: u32) -> Option<usize> {
    let s = sp.sp_scientists.iter().position(|s| s.character == ch)?;
    if let Some(sci) = sp.sp_scientists.get_mut(s) {
        sci.removed = false;
    }
    Some(s)
}

/// Retires the scientist and frees any facility it worked in, with that facility's project.
pub fn retire_scientist_in(sp: &mut SpecialProjectState, s: usize) {
    if let Some(sci) = sp.sp_scientists.get_mut(s) {
        sci.removed = true;
    }
    for f in sp.sp_facilities.iter_mut().filter(|f| f.scientist == Some(aoww_types::cast::to_u32(s))) {
        f.scientist = None;
        f.project = None;
    }
}

/// Today's breakthrough gains of one country, one per specialization.
fn add_daily_breakthrough_in(sp: &mut SpecialProjectState, c: usize, add: Vec<i64>) {
    if let Some(row) = sp.sp_breakthrough.get_mut(c) {
        row.resize(add.len(), 0);
        for (v, a) in row.iter_mut().zip(add) {
            *v += a;
        }
    }
}

/// The facility's scientist is gone: it stops, with its project.
fn unstaff_facility_in(sp: &mut SpecialProjectState, f: usize) {
    if let Some(fac) = sp.sp_facilities.get_mut(f) {
        fac.scientist = None;
        fac.project = None;
    }
}

/// Work on the facility's project, in thousandths of a day.
fn add_facility_days_in(sp: &mut SpecialProjectState, f: usize, days: i64) {
    if let Some(fac) = sp.sp_facilities.get_mut(f) {
        fac.days += days;
    }
}

/// Takes one prototype iteration's days from the facility at `(province, specialization)`
/// while it still works on `p`; returns the facility's index when it did.
fn take_iteration_in(sp: &mut SpecialProjectState, (province, specialization): (u32, u8), p: u16, iteration: i64) -> Option<usize> {
    let f = sp.sp_facilities.iter().position(|f| f.province == province && f.specialization == specialization)?;
    let fac = sp.sp_facilities.get_mut(f)?;
    if fac.project != Some(p) || fac.days < iteration {
        return None;
    }
    fac.days -= iteration;
    Some(f)
}

/// A new character with a scientist role, recruited by `c`.
pub fn generate_scientist(w: &mut World, c: u16, role: &ScientistRole) -> usize {
    let tag = w.st.tags.get(c as usize).cloned().unwrap_or_default();
    let n = w.strategic.special_projects.sp_scientists.iter().filter(|s| s.generated.is_some()).count();
    let mut id = format!("{tag}_scientist_{}", n + 1);
    while w.people.character_data.by_id.contains_key(&id) {
        id.push('_');
    }
    let name = format!("{tag} scientist {}", n + 1);
    let ch = push_scientist_character(w, &id, &name);
    if let Some(set) = w.people.characters.get_mut(c as usize) {
        set.insert(id);
    }
    add_scientist_record(w, ch, role, 1, Some(name))
}

pub fn push_scientist_character(w: &mut World, id: &str, name: &str) -> u32 {
    let data = Arc::make_mut(&mut w.people.character_data);
    let index = aoww_types::cast::to_u32(data.characters.len());
    data.by_id.insert(id.to_owned(), index);
    data.characters.push(Character { id: id.to_owned(), name: name.to_owned(), ..Default::default() });
    if w.people.character_flags.len() < data.characters.len() {
        w.people.character_flags.resize(data.characters.len(), Default::default());
    }
    index
}

/// Facilities share the game's state-level `special_project_facility` cap. They require
/// a land province, and naval facilities additionally require a coastal province.
pub fn facility_build_location_allowed(w: &World, province: u32, kind: BuildingKind) -> bool {
    if !kind.is_facility() || w.st.special_projects.facility_specialization(kind.vanilla_id()).is_none() {
        return false;
    }
    let Some(state) = state_of_province(w, province) else { return false };
    if !w.st.is_land(province as usize) || w.controller.get(province as usize).is_none_or(|&c| c == NONE) {
        return false;
    }
    let def = w.st.buildings.defs.get(kind.vanilla_id());
    if def.is_none_or(|d| d.disabled_in_dmz) && w.state_grid.state_demilitarized.get(state).copied().unwrap_or(false) {
        return false;
    }
    if (kind == BuildingKind::NavalFacility || def.is_some_and(|d| d.only_coastal))
        && !w.st.map.defs.get(province as usize).is_some_and(|p| p.coastal)
    {
        return false;
    }
    let cap = aoww_types::cast::to_usize(def.map_or(1, |d| d.state_max).max(0));
    w.strategic.special_projects.sp_facilities.iter().filter(|f| state_of_province(w, f.province) == Some(state)).count() < cap
        && !w.strategic.special_projects.sp_facilities.iter().any(|f| f.province == province)
}

pub fn add_special_project_facility(w: &mut World, province: u32, kind: BuildingKind) -> bool {
    if !facility_build_location_allowed(w, province, kind) {
        return false;
    }
    let (mut m, r) = split_special_projects(w);
    add_special_project_facility_in(&mut m, &r, province, kind)
}

/// Adds the facility; the caller checked the place with [`facility_build_location_allowed`].
pub fn add_special_project_facility_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, province: u32, kind: BuildingKind) -> bool {
    let Some(specialization) = r.st.special_projects.facility_specialization(kind.vanilla_id()) else { return false };
    m.sp.sp_facilities.push(Facility {
        province,
        specialization,
        country: r.controller.get(province as usize).map_or(NONE, |c| c.raw()),
        ..Default::default()
    });
    true
}

pub fn remove_special_project_facility(w: &mut World, province: u32, kind: BuildingKind) {
    let (mut m, r) = split_special_projects(w);
    remove_special_project_facility_in(&mut m, &r, province, kind);
}

pub fn remove_special_project_facility_in(m: &mut SpecialProjectsMut, r: &SpecialProjectsRead, province: u32, kind: BuildingKind) {
    let Some(spec) = r.st.special_projects.facility_specialization(kind.vanilla_id()) else { return };
    m.sp.sp_facilities.retain(|f| f.province != province || f.specialization != spec);
    m.sp.sp_support.retain(|s| s.facility != province);
    // Scripts may delete a facility while executing its output. Discard the ephemeral
    // index; project progress and scientist records use independent stable indices.
    if let Some(ctx) = &mut m.sp.sp_ctx {
        ctx.facility = None;
    }
}

/// The facility's research speed factor from its province's supply: supply ÷
/// `NEEDED_SUPPLY_FOR_FULL_SPEED_PROJECT`, at least `MINIMUM_PROJECT_SPEED_FACTOR_FROM_SUPPLY`.
fn facility_supply_factor(w: &World, province: u32, scientist: usize, spec: u8) -> f64 {
    let d = &w.st.defines;
    let Some(&supply) = w.supply.get(province as usize) else { return 1.0 };
    let needed = d.sp_supply_for_full_speed as f64
        * (1.0 + scientist_trait_sum(w, scientist, spec, |t| t.facility_supply_consumption_factor)).max(0.0);
    if needed <= 0.0 {
        return 1.0;
    }
    (supply as f64 / 100.0 / needed).clamp(d.sp_min_supply_factor as f64, 1.0)
}

/// Work before supply/resource penalties. Damaged, captured, unstaffed and
/// fully incapacitated facilities do not draw project resources.
fn special_project_work_speed(w: &World, host: &dyn PoliticsHost, facility: &Facility) -> f64 {
    let Some(p) = facility.project else {
        return 0.0;
    };
    let Some(def) = w.st.special_projects.projects.get(p as usize) else {
        return 0.0;
    };
    let c = facility.country as usize;
    if facility.damage > 0
        || w.alive.get(c) != Some(&true)
        || w.controller.get(facility.province as usize) != Some(&aoww_types::CountryId(facility.country))
        || special_project_completed(w, facility.country, p)
    {
        return 0.0;
    }
    let Some(s) = facility.scientist.map(|s| s as usize) else {
        return 0.0;
    };
    if w.strategic.special_projects.sp_scientists.get(s).is_none_or(|s| s.removed)
        || scientist_country(w, host, s) != facility.country
        || scientist_level(w, s, def.specialization) == 0
    {
        return 0.0;
    }
    let mut lead = (1.0
        + scientist_project_speed(w, s, p)
        + w.countries.country_mods.get(c).map_or(0.0, |m| m.special_project_speed_factor as f64)
        + host.special_project_country_speed(w, CountryId(facility.country), p)
        + state_of_province(w, facility.province)
            .map_or(0.0, |state| host.geographic_state_modifier(w, state, &format!("{}_speed_factor", def.id))))
    .max(0.0);
    if w.strategic.special_projects.sp_scientists.get(s).is_some_and(|sci| sci.injured_until > w.day) {
        lead *= w.st.defines.sp_injured_factor as f64;
    }
    lead + host.supportive_project_speed(w, facility.province, p)
}

/// Daily prototype demand, separate from manufacturing's `res_need`.
/// Sum in stable facility order and only charge work which can proceed.
pub fn special_project_resource_demand(w: &World, host: &dyn PoliticsHost, country: CountryId) -> [f64; res::N] {
    let mut demand = [0.0; res::N];
    for f in &w.strategic.special_projects.sp_facilities {
        if f.country != country || special_project_work_speed(w, host, f) <= 0.0 {
            continue;
        }
        let Some(def) = f.project.and_then(|id| w.st.special_projects.projects.get(id as usize)) else {
            continue;
        };
        for &(resource, amount) in &def.resources {
            if let Some(slot) = demand.get_mut(resource) {
                *slot += amount;
            }
        }
    }
    demand
}

/// Allocate resources left after production proportionally among active facilities. Each
/// resource is shared once; a second project cannot reuse the first one's allocation.
fn project_resource_factor(w: &World, host: &dyn PoliticsHost, c: u16, p: u16) -> f64 {
    let Some(def) = w.st.special_projects.projects.get(p as usize) else { return 1.0 };
    let demand = special_project_resource_demand(w, host, CountryId(c));
    let mut ratio = 1.0f64;
    for &(r, amount) in &def.resources {
        if amount <= 0.0 {
            continue;
        }
        let get = |v: &Vec<[i32; res::N]>| v.get(c as usize).and_then(|x| x.get(r)).copied().unwrap_or(0) as f64;
        let spare = (get(&w.commerce.trade.res_production) + get(&w.commerce.trade.res_imported)
            - get(&w.commerce.trade.res_exported)
            - get(&w.commerce.trade.res_need))
        .max(0.0);
        ratio = ratio.min(spare / demand.get(r).copied().unwrap_or(0.0).max(amount));
    }
    ratio.clamp(w.st.defines.sp_min_resource_factor as f64, 1.0)
}
