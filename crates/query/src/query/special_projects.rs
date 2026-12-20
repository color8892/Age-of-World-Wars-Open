//! Special-project projections and eligibility checks shared by GUI and headless player operations.
use crate::view::special_projects::*;
use aoww_commands::Command;
use aoww_country::special_projects::PERCENT;
use aoww_types::CountryId;
use aoww_world::World;

pub fn start_command(bindings: &crate::Bindings, w: &World, owner: u16, facility: u32, project: &str) -> Result<Command, String> {
    let f = w.strategic.special_projects.sp_facilities.iter().position(|f| f.province == facility).ok_or("facility not found")?;
    let project = w.st.special_projects.project(project).ok_or("unknown special project")?;
    aoww_sim_politics::special_projects::special_project_start_check(w, bindings.politics, owner, f, project)
        .map_err(aoww_commands::CommandError::from)
        .map_err(|error| error.to_string())?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::StartSpecialProject { owner: CountryId(owner), facility, project }))
}

pub use crate::model::preflight::cancel_special_project_command as cancel_command;

pub fn assign_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    facility: u32,
    scientist: Option<&str>,
) -> Result<Command, String> {
    let f = w
        .strategic
        .special_projects
        .sp_facilities
        .iter()
        .position(|f| {
            f.province == facility && f.country == owner && w.controller.get(f.province as usize) == Some(&aoww_types::CountryId(owner))
        })
        .ok_or("not your facility")?;
    let scientist = scientist
        .map(|id| {
            w.strategic
                .special_projects
                .sp_scientists
                .iter()
                .position(|s| s.id == id)
                .map(|s| aoww_types::cast::to_u32(s))
                .ok_or("unknown scientist")
        })
        .transpose()?;
    aoww_sim_politics::special_projects::assign_scientist_check(w, bindings.politics, owner, f, scientist)
        .map_err(aoww_commands::CommandError::from)
        .map_err(|error| error.to_string())?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::AssignScientist { owner: CountryId(owner), facility, scientist }))
}

pub fn recruit_command(bindings: &crate::Bindings, w: &World, owner: u16, specialization: &str) -> Result<Command, String> {
    let specialization = w.st.special_projects.specialization(specialization).ok_or("unknown specialization")?;
    if w.alive.get(owner as usize) != Some(&true) || w.people.characters.get(owner as usize).is_none() {
        return Err("invalid or inactive owner".into());
    }
    if w.politics.political_power.get(owner as usize).is_none_or(|&pp| {
        pp < aoww_types::cast::f64_to_i32(
            (aoww_sim_politics::special_projects::scientist_recruit_cost(w, bindings.politics, owner) * 100.0).round(),
        )
    }) {
        return Err("not enough political power".into());
    }
    Ok(Command::Operations(aoww_commands::OperationsCommand::RecruitScientist { owner: CountryId(owner), specialization }))
}

pub fn support_command(
    bindings: &crate::Bindings,
    w: &World,
    owner: u16,
    scientist: &str,
    facility: Option<u32>,
) -> Result<Command, String> {
    let scientist = aoww_types::cast::to_u32(
        w.strategic.special_projects.sp_scientists.iter().position(|s| s.id == scientist).ok_or("unknown scientist")?,
    );
    aoww_sim_land::supportive_scientists::support_scientist_check(w, bindings.land, CountryId(owner), scientist, facility)
        .map_err(aoww_commands::CommandError::from)
        .map_err(|error| error.to_string())?;
    Ok(Command::Operations(aoww_commands::OperationsCommand::SupportScientist { owner: CountryId(owner), scientist, facility }))
}

pub fn scientists(bindings: &crate::Bindings, w: &World, owner: u16) -> Vec<ScientistView> {
    w.strategic
        .special_projects
        .sp_scientists
        .iter()
        .enumerate()
        .filter(|(s, x)| !x.removed && aoww_sim_politics::special_projects::scientist_country(w, bindings.politics, *s) == owner)
        .filter_map(|(s, x)| {
            Some(ScientistView {
                id: x.id.clone(),
                name: w.people.character_data.characters.get(x.character as usize)?.name.clone(),
                skills: w.st.special_projects.specializations.iter().cloned().zip(x.levels.iter().copied()).collect(),
                traits: x.traits.iter().filter_map(|&t| w.st.special_projects.traits.get(t as usize).map(|t| t.id.clone())).collect(),
                injured_days: x.injured_until.saturating_sub(w.day),
                facility: aoww_sim_politics::special_projects::scientist_facility(w, s)
                    .and_then(|f| w.strategic.special_projects.sp_facilities.get(f))
                    .map(|f| f.province),
                support_facility: aoww_sim_land::supportive_scientists::scientist_support(w, s).map(|s| s.facility),
            })
        })
        .collect()
}

pub fn panel(bindings: &crate::Bindings, w: &World, country: u16) -> SpecialProjectPanel {
    let sp = &w.st.special_projects;
    let cost = aoww_sim_politics::special_projects::scientist_recruit_cost(w, bindings.politics, country);
    SpecialProjectPanel {
        country,
        breakthroughs: sp
            .specializations
            .iter()
            .enumerate()
            .map(|(i, name)| {
                (name.clone(), aoww_sim_politics::special_projects::breakthrough_points(w, country, aoww_types::cast::to_u8(i)))
            })
            .collect(),
        faction_sharing_bonus: aoww_sim_land::supportive_scientists::supportive_faction_sharing(w, bindings.land, CountryId(country)),
        equipment_rewards: w
            .countries
            .equipment_rewards
            .iter()
            .filter(|reward| reward.country == country && !reward.retired)
            .map(|reward| EquipmentRewardView {
                id: reward.id,
                name: reward.name.clone(),
                prefix: reward.prefix.clone(),
                project: reward.project.and_then(|p| sp.projects.get(p as usize)).map(|p| p.id.clone()),
                equipment: reward.selector.clone(),
                instant: reward.instant,
                stats: reward.bonus.iter().map(|(key, value)| (key.clone(), *value)).collect(),
            })
            .collect(),
        supporting: w
            .strategic
            .special_projects
            .sp_support
            .iter()
            .filter(|s| aoww_sim_politics::special_projects::scientist_country(w, bindings.politics, s.scientist as usize) == country)
            .filter_map(|s| {
                let scientist = w.strategic.special_projects.sp_scientists.get(s.scientist as usize)?;
                Some(SupportScientistView {
                    scientist: s.scientist,
                    id: scientist.id.clone(),
                    name: w.people.character_data.characters.get(scientist.character as usize)?.name.clone(),
                    facility: s.facility,
                    host: w.st.tags.get(s.host as usize)?.clone(),
                    project: sp.projects.get(s.project as usize)?.id.clone(),
                    active: aoww_sim_land::supportive_scientists::supportive_binding_active(w, bindings.land, s),
                })
            })
            .collect(),
        support_targets: w
            .strategic
            .special_projects
            .sp_facilities
            .iter()
            .filter_map(|f| {
                let project = f.project?;
                (f.country != country
                    && aoww_world::same_faction(w, country, f.country)
                    && w.controller.get(f.province as usize) == Some(&aoww_types::CountryId(f.country))
                    && w.alive.get(f.country as usize) == Some(&true)
                    && !w.wars.at_war(country, f.country))
                .then_some((f, project))
            })
            .filter_map(|(f, project)| {
                Some(SupportTargetView {
                    facility: f.province,
                    host: w.st.tags.get(f.country as usize)?.clone(),
                    project: sp.projects.get(project as usize)?.id.clone(),
                    specialization: sp.specializations.get(f.specialization as usize)?.clone(),
                    filled: aoww_types::cast::to_u32(
                        aoww_sim_land::supportive_scientists::supportive_scientists_for_project(w, bindings.land, f.province, project)
                            .len(),
                    ),
                    limit: w.st.defines.sp_supportive_limit,
                    candidates: w
                        .strategic
                        .special_projects
                        .sp_scientists
                        .iter()
                        .enumerate()
                        .filter(|(s, _)| {
                            aoww_sim_land::supportive_scientists::support_scientist_check(
                                w,
                                bindings.land,
                                CountryId(country),
                                aoww_types::cast::to_u32(*s),
                                Some(f.province),
                            )
                            .map_err(aoww_commands::CommandError::from)
                            .is_ok()
                        })
                        .filter_map(|(s, x)| {
                            Some(SupportCandidateView {
                                scientist: aoww_types::cast::to_u32(s),
                                id: x.id.clone(),
                                name: w.people.character_data.characters.get(x.character as usize)?.name.clone(),
                                level: aoww_sim_politics::special_projects::scientist_level(w, s, f.specialization),
                            })
                        })
                        .collect(),
                })
            })
            .collect(),
        facilities: w
            .strategic
            .special_projects
            .sp_facilities
            .iter()
            .enumerate()
            .filter(|(_, f)| f.country == country && w.controller.get(f.province as usize) == Some(&aoww_types::CountryId(country)))
            .map(|(index, f)| {
                let scientist = f.scientist.and_then(|s| w.strategic.special_projects.sp_scientists.get(s as usize));
                let active = f.project.and_then(|p| sp.projects.get(p as usize));
                FacilityView {
                    id: f.province,
                    province: f.province,
                    specialization: f.specialization,
                    specialization_id: sp.specializations.get(f.specialization as usize).cloned().unwrap_or_default(),
                    scientist: scientist.and_then(|s| w.people.character_data.characters.get(s.character as usize)).map(|s| s.name.clone()),
                    scientist_level: f
                        .scientist
                        .map_or(0, |s| aoww_sim_politics::special_projects::scientist_level(w, s as usize, f.specialization)),
                    injured_days: scientist.map_or(0, |s| s.injured_until.saturating_sub(w.day)),
                    damage: f.damage as f64 / 1_000.0,
                    supporters: f.project.map_or(0, |p| {
                        aoww_types::cast::to_u32(
                            aoww_sim_land::supportive_scientists::supportive_scientists_for_project(w, bindings.land, f.province, p).len(),
                        )
                    }),
                    support_speed: f
                        .project
                        .map_or(0.0, |p| aoww_sim_land::supportive_scientists::supportive_project_speed(w, bindings.land, f.province, p)),
                    candidates: w
                        .strategic
                        .special_projects
                        .sp_scientists
                        .iter()
                        .enumerate()
                        .filter(|(s, x)| {
                            !x.removed
                                && x.injured_until <= w.day
                                && aoww_sim_politics::special_projects::scientist_country(w, bindings.politics, *s) == country
                                && aoww_sim_politics::special_projects::scientist_facility(w, *s).is_none()
                                && aoww_sim_land::supportive_scientists::scientist_support(w, *s).is_none()
                                && aoww_sim_politics::special_projects::scientist_level(w, *s, f.specialization) > 0
                        })
                        .filter_map(|(s, x)| {
                            Some((
                                aoww_types::cast::to_u32(s),
                                w.people.character_data.characters.get(x.character as usize)?.name.clone(),
                                aoww_sim_politics::special_projects::scientist_level(w, s, f.specialization),
                            ))
                        })
                        .collect(),
                    recruit_cost: cost,
                    can_recruit: w.politics.political_power.get(country as usize).is_some_and(|&pp| pp as f64 >= cost * 100.0),
                    active_project: active.map(|p| p.id.clone()),
                    progress: f
                        .project
                        .and_then(|p| aoww_sim_politics::special_projects::project_state(w, country, p))
                        .map_or(0.0, |s| s.progress as f64 / PERCENT as f64),
                    iteration_days: f.days as f64 / 1_000.0,
                    prototype_time: active.map_or(0, |p| p.prototype_time),
                    projects: sp
                        .projects
                        .iter()
                        .enumerate()
                        .filter(|(project_index, p)| {
                            p.specialization == f.specialization
                                && p.allowed.as_ref().is_none_or(|s| (bindings.trigger)(w, s, country) == Some(true))
                                && p.visible.as_ref().is_none_or(|s| {
                                    (bindings.sp_trigger)(
                                        w,
                                        s,
                                        aoww_sim_politics::special_projects::sp_context(
                                            w,
                                            country,
                                            aoww_types::cast::to_u16(*project_index),
                                            Some(index),
                                        ),
                                    ) == Some(true)
                                })
                        })
                        .map(|(p, def)| ProjectView {
                            id: aoww_types::cast::to_u16(p),
                            token: def.id.clone(),
                            completed: aoww_sim_politics::special_projects::special_project_completed(
                                w,
                                country,
                                aoww_types::cast::to_u16(p),
                            ),
                            progress: aoww_sim_politics::special_projects::project_state(w, country, aoww_types::cast::to_u16(p))
                                .map_or(0.0, |s| s.progress as f64 / PERCENT as f64),
                            blocked: aoww_sim_politics::special_projects::special_project_start_check(
                                w,
                                bindings.politics,
                                country,
                                index,
                                aoww_types::cast::to_u16(p),
                            )
                            .map_err(aoww_commands::CommandError::from)
                            .err()
                            .map(|error| error.to_string()),
                        })
                        .collect(),
                }
            })
            .collect(),
    }
}
