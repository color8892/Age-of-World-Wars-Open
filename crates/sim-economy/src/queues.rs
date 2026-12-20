//! Training and construction queue edits shared by Core commands.
use crate::{CommandError, DivisionTemplate, EconomyHost, Training};
use aoww_country::ai::{BuildingKind, CONVERT_PROVINCE, Construction, Project};
use aoww_types::CountryId;
use aoww_world::World;

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;

fn selection(queue: &[Training], start: usize, count: usize) -> Option<std::ops::Range<usize>> {
    let range = start..start.checked_add(count)?;
    let selected = queue.get(range.clone())?;
    let first = selected.first()?;
    selected.iter().all(|t| t.template_id == first.template_id && t.colonial_from == first.colonial_from).then_some(range)
}

fn checked_run(queue: &[Training], start: usize, count: u16) -> Result<usize, CommandError> {
    let Some(first) = queue.get(start) else {
        return Err(CommandError::not_found("training run"));
    };
    if start > 0 && queue.get(start - 1).is_some_and(|prev| prev.same_run(first)) {
        return Err(CommandError::invalid("training selection does not start at a run boundary"));
    }
    let run = queue.get(start..).map_or(0, |tail| tail.iter().take_while(|t| t.same_run(first)).count());
    if run != count as usize {
        return Err(CommandError::stale("training run changed"));
    }
    Ok(run)
}

fn fresh_entry(last: &Training, days_left: u16) -> Training {
    Training {
        template_id: last.template_id,
        priority: last.priority,
        deploy_state: last.deploy_state,
        veteran_manpower: last.veteran_manpower,
        colonial_from: last.colonial_from,
        days_left,
        ..Training::default()
    }
}

fn conversion_count(queue: &[Project], state: u32, to_military: bool, have: i32, count: u16) -> i32 {
    let queued = aoww_types::cast::to_i32(
        queue.iter().filter(|p| p.is_conversion() && p.state == state && (p.kind == BuildingKind::MilitaryFactory) == to_military).count(),
    );
    i32::from(count).min(have.saturating_sub(queued))
}

fn transfer_project(con: &mut Construction) -> Option<Project> {
    let (state, kind) = con.target.take()?;
    Some(Project { state, kind, progress: std::mem::take(&mut con.progress), ..Project::default() })
}

/// Ordinary and railway orders preserve the current AI project ahead of new work.
pub fn begin_manual_build(w: &mut World, c: usize) {
    if let Some(manual) = w.production.build_manual.get_mut(c) {
        *manual = true;
    }
    if let Some(q) = w.production.build_queue.get_mut(c)
        && let Some(project) = w.countries.construction.get_mut(c).and_then(transfer_project)
    {
        q.push(project);
    }
}

fn check_recruitment_cap(
    w: &World,
    host: &dyn crate::EconomyEquipmentHost,
    owner: CountryId,
    t: &DivisionTemplate,
    n: usize,
) -> Result<(), CommandError> {
    let (sf, other) = t.special_forces_split(&w.st.unit_data);
    let count = aoww_types::cast::to_i64(n);
    if !host.special_forces_change_allowed(w, owner, sf as i64 * count, other as i64 * count) {
        return Err(CommandError::invalid("recruitment exceeds special forces capacity"));
    }
    Ok(())
}

/// Handles `EconomyCommand::Recruit`.
pub fn recruit(w: &mut World, host: &dyn EconomyHost, owner: CountryId, template: u8, count: u16) -> Result<(), CommandError> {
    let c = owner.index();
    let Some(t) = w.training_state.templates.get(c).and_then(|ts| ts.get(template as usize)) else {
        return Err(CommandError::not_found("recruitment template"));
    };
    let days = host.country_training_days(w, c, t);
    let n = (count as usize).min(100usize.saturating_sub(w.training_state.training.get(c).map_or(0, Vec::len)));
    if n == 0 {
        return Err(CommandError::invalid("training queue is full or recruitment count is zero"));
    }
    // Training that would take the country over its special forces cap is refused.
    check_recruitment_cap(w, host, owner, t, n)?;
    let priority = t.priority;
    w.training_state.set_recruit_manual(c, true);
    let veteran_manpower = host.exile_host(w, owner.raw()).is_some();
    let entry = Training {
        template_id: template,
        days_left: days,
        priority,
        deploy_state: u32::MAX,
        started: false,
        veteran_manpower,
        equipment: [0; crate::KINDS],
        named_equipment: Default::default(),
        colonial_from: None,
        subject_manpower: 0,
    };
    w.training_state.queue_training(c, entry, n);
    Ok(())
}

/// Handles `EconomyCommand::SetTrainingPriority`.
pub fn set_priority(w: &mut World, owner: CountryId, index: u16, count: u16, priority: u8) -> Result<(), CommandError> {
    if priority > DivisionTemplate::PRIORITY_HIGH || count == 0 {
        return Err(CommandError::invalid("invalid training priority or empty selection"));
    }
    let c = owner.index();
    let start = index as usize;
    let Some(selected) = w.training_state.training.get(c).and_then(|q| selection(q, start, count as usize)) else {
        return Err(CommandError::stale("training selection changed"));
    };
    if let Some(slice) = w.training_state.training_run_mut(c, selected) {
        for t in slice {
            t.priority = priority;
        }
    }
    Ok(())
}

/// Handles `EconomyCommand::SetTrainingLocation`.
pub fn set_location(w: &mut World, owner: CountryId, index: u16, count: u16, state: u32) -> Result<(), CommandError> {
    if count == 0 || state as usize >= w.st.states.len() || aoww_world::state_holder(w, state as usize) != owner {
        return Err(CommandError::invalid("invalid training location or empty selection"));
    }
    let c = owner.index();
    let start = index as usize;
    let Some(selected) = w.training_state.training.get(c).and_then(|q| selection(q, start, count as usize)) else {
        return Err(CommandError::stale("training selection changed"));
    };
    if let Some(slice) = w.training_state.training_run_mut(c, selected) {
        for t in slice {
            t.deploy_state = state;
        }
    }
    Ok(())
}

/// Handles `EconomyCommand::ResizeTrainingRun`.
pub fn resize(
    w: &mut World,
    host: &dyn crate::EconomyEquipmentHost,
    owner: CountryId,
    index: u16,
    count: u16,
    increase: bool,
    cancel_training_at: fn(&mut World, usize, usize),
) -> Result<(), CommandError> {
    if count == 0 {
        return Err(CommandError::invalid("training run count cannot be zero"));
    }
    let c = owner.index();
    let start = index as usize;
    let Some(queue) = w.training_state.training.get(c) else {
        return Err(CommandError::not_found("training run"));
    };
    let run = checked_run(queue, start, count)?;
    if increase {
        if queue.len() >= 100 {
            return Err(CommandError::forbidden("training queue is full"));
        }
        let Some(last) = queue.get(start + run - 1) else {
            return Err(CommandError::not_found("training run"));
        };
        let Some(template) = w.training_state.templates.get(c).and_then(|ts| ts.get(last.template_id as usize)) else {
            return Err(CommandError::not_found("training template"));
        };
        let (sf, other) = template.special_forces_split(&w.st.unit_data);
        if !host.special_forces_change_allowed(w, owner, sf as i64, other as i64) {
            return Err(CommandError::invalid("recruitment exceeds special forces capacity"));
        }
        let added = fresh_entry(last, host.country_training_days(w, c, template));
        w.training_state.insert_training(c, start + run, added);
    } else {
        if run <= 1 {
            return Err(CommandError::invalid("training run cannot be reduced below one"));
        }
        cancel_training_at(w, c, start + run - 1);
    }
    w.training_state.set_recruit_manual(c, true);
    Ok(())
}

/// Handles `EconomyCommand::Build`.
pub fn build(w: &mut World, host: &dyn EconomyHost, owner: CountryId, state: u32, province: u32, kind: BuildingKind, count: u16) {
    let c = owner.index();
    if c < w.production.build_queue.len() && count > 0 && host.queueable_levels(w, owner, state, province, kind) > 0 {
        begin_manual_build(w, c);
        // Taking over the AI project can change the remaining level limit.
        let n = (count as i32).min(host.queueable_levels(w, owner, state, province, kind)).max(0);
        if let Some(q) = w.production.build_queue.get_mut(c) {
            for _ in 0..n {
                q.push(Project { state, province, target_province: 0, rail_level: 0, kind, repair: false, progress: 0 });
            }
        }
    }
}

/// Handles `EconomyCommand::ConvertFactories`.
pub fn convert_factories(w: &mut World, owner: CountryId, state: u32, to_military: bool, count: u16) -> Result<(), CommandError> {
    let (mut econ, read) = crate::world_view::split(w);
    convert_factories_in(&mut econ, &read, owner, state, to_military, count)
}

pub fn convert_factories_in(
    econ: &mut crate::world_view::EconomyMut<'_>,
    read: &crate::world_view::EconomyRead<'_>,
    owner: CountryId,
    state: u32,
    to_military: bool,
    count: u16,
) -> Result<(), CommandError> {
    let c = owner.index();
    let s = state as usize;
    if c >= econ.production.build_queue.len() || s >= read.st.states.len() || read.state_owner.get(s).copied() != Some(owner) {
        return Err(CommandError::invalid("the state does not belong to the country"));
    }
    let have = if to_military {
        econ.buildings.state_civ.get(s).copied().unwrap_or(0)
    } else {
        econ.buildings.state_mil.get(s).copied().unwrap_or(0)
    };
    let queue = econ.production.build_queue.get(c).ok_or_else(|| CommandError::invalid("missing construction queue"))?;
    let n = conversion_count(queue, state, to_military, have, count);
    if n <= 0 {
        return Err(CommandError::forbidden("no factory of that kind left to convert in the state"));
    }
    if let Some(manual) = econ.production.build_manual.get_mut(c) {
        *manual = true;
    }
    let kind = if to_military { BuildingKind::MilitaryFactory } else { BuildingKind::CivilFactory };
    if let Some(q) = econ.production.build_queue.get_mut(c) {
        for _ in 0..n {
            q.push(Project { state, province: CONVERT_PROVINCE, target_province: 0, rail_level: 0, kind, repair: false, progress: 0 });
        }
    }
    Ok(())
}

/// Handles `EconomyCommand::RecruitColonial`.
pub fn recruit_colonial(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    subject: CountryId,
    template: u8,
    count: u16,
) -> Result<(), CommandError> {
    let (c, s) = (owner.index(), subject.index());
    if c >= w.training_state.templates.len()
        || s >= w.training_state.templates.len()
        || w.diplomacy.subjects.overlord.get(s).copied().flatten() != Some(owner.raw())
    {
        return Err(CommandError::forbidden("colonial recruitment requires an owned subject with templates"));
    }
    if aoww_world::subject_tier(w, subject.raw()).is_none_or(|t| t.manpower_share <= 0.0) {
        return Err(CommandError::forbidden("subject does not contribute manpower"));
    }
    let n = (count as usize).min(100usize.saturating_sub(w.training_state.training.get(c).map_or(0, Vec::len)));
    if n == 0 {
        return Err(CommandError::invalid("training queue is full or recruitment count is zero"));
    }
    let Some(source) = w.training_state.templates.get(s).and_then(|ts| ts.get(template as usize)).cloned() else {
        return Err(CommandError::not_found("subject template"));
    };
    // The owner works from a copy of the subject's template, made once.
    let tag = w.st.tags.get(s).map_or("", String::as_str);
    let name = format!("{} ({})", source.name, tag);
    let owner_templates = w.training_state.templates.get(c);
    let cached = owner_templates.and_then(|ts| ts.iter().position(|t| t.name == name));
    let t = cached.and_then(|i| owner_templates.and_then(|ts| ts.get(i))).unwrap_or(&source);
    let days = host.country_training_days(w, c, t);
    let priority = t.priority;
    check_recruitment_cap(w, host, owner, t, n)?;
    let index = if let Some(index) = cached {
        index
    } else {
        if w.training_state.templates.get(c).is_some_and(|ts| ts.len() >= 256) {
            return Err(CommandError::forbidden("template limit reached"));
        }
        let Some(next) = w.training_state.next_template_id.checked_add(1) else {
            return Err(CommandError::invalid("template id exhausted"));
        };
        if w.training_state.templates.iter().flatten().any(|t| t.id == w.training_state.next_template_id) {
            return Err(CommandError::conflict("template id already in use"));
        }
        let mut copy = source;
        copy.name = name;
        copy.id = w.training_state.next_template_id;
        let Some(new_idx) = w.training_state.push_template(c, copy, next) else {
            return Err(CommandError::forbidden("colonial recruitment requires an owned subject with templates"));
        };
        host.refresh_template_combat_of(w, owner.raw());
        new_idx
    };
    w.training_state.set_recruit_manual(c, true);
    let entry = Training {
        template_id: aoww_types::cast::to_u8(index),
        days_left: days,
        priority,
        deploy_state: u32::MAX,
        started: false,
        veteran_manpower: false,
        equipment: [0; crate::KINDS],
        named_equipment: Default::default(),
        colonial_from: Some(subject.raw()),
        subject_manpower: 0,
    };
    w.training_state.queue_training(c, entry, n);
    Ok(())
}

/// Handles `EconomyCommand::BuildRailway`.
pub fn build_railway(
    w: &mut World,
    host: &dyn EconomyHost,
    owner: CountryId,
    start: u32,
    target: u32,
    levels: u8,
) -> Result<(), CommandError> {
    if levels == 0 || owner.index() >= w.production.build_queue.len() {
        return Err(CommandError::invalid("invalid railway level count or owner"));
    }
    let Some(path) = crate::supply::railway::railway_build_route(w, host, owner.raw(), start, target) else {
        return Err(CommandError::forbidden("railway route is not buildable"));
    };
    let mut projects = Vec::new();
    let max_level = w.st.defines.max_railway_level;
    for pair in path.windows(2) {
        let [a, b] = *pair else { continue };
        let available = crate::supply::railway::railway_queueable_levels(w, host, owner.raw(), a, b);
        if available == 0 {
            continue;
        }
        let next = max_level - available + 1;
        for extra in 0..levels.min(available) {
            projects.push(Project {
                state: w.st.state_for_province.get(a as usize).copied().unwrap_or(aoww_types::StateId::NONE).raw(),
                province: a,
                target_province: b,
                rail_level: next + extra,
                kind: BuildingKind::Railway,
                repair: false,
                progress: 0,
            });
        }
    }
    if projects.is_empty() {
        return Err(CommandError::forbidden("no railway levels can be queued"));
    }
    let c = owner.index();
    begin_manual_build(w, c);
    if let Some(q) = w.production.build_queue.get_mut(c) {
        q.extend(projects);
    }
    Ok(())
}
