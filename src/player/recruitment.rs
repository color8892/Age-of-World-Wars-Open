//! Player recruitment, full template layouts and actual training queue operations.
use super::{Action, TemplateDraft, army, diplomacy};
use crate::sim::CountryId;
use crate::sim::{Command, DivisionTemplate, EquipmentType, Training, World};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

fn template(w: &World, owner: u16, index: u8, expected: u32) -> Result<&DivisionTemplate, String> {
    let template =
        w.training_state.templates.get(owner as usize).and_then(|ts| ts.get(index as usize)).ok_or("template not found in this country")?;
    if template.id != expected {
        return Err("template index has changed; query the current template ID".into());
    }
    Ok(template)
}
fn name(value: &str) -> Result<String, String> {
    let name = value.trim();
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err("template name requires 1..128 printable characters".into());
    }
    Ok(name.into())
}
fn draft(w: &World, data: &TemplateDraft, is_army_hq: bool) -> Result<DivisionTemplate, String> {
    if data.battalions.is_empty() || data.battalions.len() > 25 {
        return Err("select 1..25 line battalion cells".into());
    }
    if data.priority > DivisionTemplate::PRIORITY_HIGH {
        return Err("template priority must be 0, 1 or 2".into());
    }
    if data.support.len() > DivisionTemplate::SUPPORT_SLOTS as usize {
        return Err("at most five support companies are allowed".into());
    }
    let mut template = DivisionTemplate {
        name: name(&data.name)?,
        priority: data.priority,
        foreign_equipment: data.foreign_equipment,
        is_army_hq,
        ..Default::default()
    };
    let cells: Vec<_> = data.battalions.iter().map(|cell| (cell.column as usize, cell.row as usize, cell.unit.as_str())).collect();
    template.replace_layout_cells(&cells, &w.st.unit_data)?;
    let mut seen = BTreeSet::new();
    for company in &data.support {
        if !seen.insert(company) {
            return Err("duplicate support company".into());
        }
        match company.as_str() {
            "artillery" => template.support_artillery = true,
            "engineer" => template.engineer = true,
            "recon" => template.recon = true,
            other => template.set_extra_support_named(other, true)?,
        }
    }
    if let Some(error) = template.unit_requirements_error(&w.st.unit_data) {
        return Err(error);
    }
    Ok(template)
}
fn new_template_room(w: &World, owner: u16) -> Result<(), String> {
    if w.training_state.templates.get(owner as usize).is_some_and(|t| t.len() >= 256) {
        return Err("template limit reached".into());
    }
    if w.training_state.next_template_id == u32::MAX
        || w.training_state.templates.iter().flatten().any(|t| t.id == w.training_state.next_template_id)
    {
        return Err("template ID exhausted or already reserved".into());
    }
    Ok(())
}
fn validate_template(w: &World, owner: u16, template: &DivisionTemplate, index: Option<u8>) -> Result<(), String> {
    if !template.layout_valid(&w.st.unit_data) || template.support_slots_used() > DivisionTemplate::SUPPORT_SLOTS {
        return Err("invalid template layout or support count".into());
    }
    if let Some(error) = template.unit_requirements_error(&w.st.unit_data) {
        return Err(error);
    }
    let c = owner as usize;
    let templates = w.training_state.templates.get(c).map_or(&[][..], Vec::as_slice);
    let researched = w.research.researched.get(c).map_or(&[][..], Vec::as_slice);
    if let Some(unit) =
        template.newly_unavailable_subunit(templates, index.map(usize::from), &w.st.tech, researched, &w.st.unit_data, &w.st.installed_dlcs)
    {
        let kind = if template.is_army_hq { "HQ" } else { "ordinary" };
        return Err(format!("subunit unavailable in {kind} template: {unit}"));
    }
    let cost =
        template.save_xp_cost(templates, index.map(usize::from), &w.st.defines).ok_or("unknown source template")?.saturating_mul(100);
    if w.experience.army_experience.get(c).copied().unwrap_or(0) < cost {
        return Err("not enough army experience to save this template".into());
    }
    Ok(())
}
fn same_run(a: &Training, b: &Training) -> bool {
    a.same_run(b)
}
fn training_range(w: &World, owner: u16, index: u16, count: u16, day: u32, expected: u32) -> Result<Range<usize>, String> {
    if day != w.day {
        return Err("training query is from an earlier day; refresh the queue".into());
    }
    if count == 0 {
        return Err("training selection must be positive".into());
    }
    let queue = w.training_state.training.get(owner as usize).ok_or("player country is invalid")?;
    let start = index as usize;
    let end = start.checked_add(count as usize).ok_or("training range overflow")?;
    let range = queue.get(start..end).ok_or("training range no longer exists")?;
    let first = range.first().ok_or("training selection is empty")?;
    template(w, owner, first.template_id, expected)?;
    if range.iter().any(|entry| entry.template_id != first.template_id || entry.colonial_from != first.colonial_from) {
        return Err("training range mixes templates or colonial sources".into());
    }
    Ok(start..end)
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let c = owner as usize;
    let command = match action {
        Action::Recruit { template: index, expected_template_id, count, subject } => {
            if *count == 0 || w.training_state.training.get(c).is_none_or(|t| t.len().saturating_add(*count as usize) > 100) {
                return Err("request 1..100 divisions within the available training capacity".into());
            }
            if let Some(tag) = subject {
                let subject = diplomacy::target(w, owner, tag)?;
                if w.diplomacy.subjects.overlord.get(subject as usize).copied().flatten() != Some(owner)
                    || crate::query::client::colonial_manpower_share(w, subject).is_none_or(|share| share <= 0.0)
                {
                    return Err("subject does not provide colonial manpower".into());
                }
                let source = template(w, subject, *index, *expected_template_id)?;
                let copy_name = format!("{} ({})", source.name, w.st.tags.get(subject as usize).map_or("", String::as_str));
                if !w.training_state.templates.get(c).is_some_and(|ts| ts.iter().any(|t| t.name == copy_name)) {
                    new_template_room(w, owner)?;
                }
                Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
                    owner: CountryId(owner),
                    subject: CountryId(subject),
                    template: *index,
                    count: *count,
                })
            } else {
                template(w, owner, *index, *expected_template_id)?;
                Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template: *index, count: *count })
            }
        }
        Action::TrainingPriority { index, count, expected_day, expected_template_id, priority } => {
            training_range(w, owner, *index, *count, *expected_day, *expected_template_id)?;
            if *priority > DivisionTemplate::PRIORITY_HIGH {
                return Err("training priority must be 0, 1 or 2".into());
            }
            Command::Economy(crate::sim::EconomyCommand::SetTrainingPriority {
                owner: CountryId(owner),
                index: *index,
                count: *count,
                priority: *priority,
            })
        }
        Action::TrainingLocation { index, count, expected_day, expected_template_id, state } => {
            training_range(w, owner, *index, *count, *expected_day, *expected_template_id)?;
            let state = crate::query::client::state_index(w, *state).ok_or("unknown public state ID")?;
            if aoww_core::sim::world_map_state::state_holder(w, state) != owner {
                return Err("deployment state must be controlled by your country".into());
            }
            Command::Economy(crate::sim::EconomyCommand::SetTrainingLocation {
                owner: CountryId(owner),
                index: *index,
                count: *count,
                state: aoww_types::cast::to_u32(state),
            })
        }
        Action::TrainingResize { index, count, expected_day, expected_template_id, increase } => {
            let range = training_range(w, owner, *index, *count, *expected_day, *expected_template_id)?;
            let queue = w.training_state.training.get(c).map_or(&[][..], Vec::as_slice);
            let first = queue.get(range.start).ok_or("training selection is empty")?;
            if range.start > 0 && queue.get(range.start - 1).is_some_and(|prev| same_run(prev, first))
                || queue.get(range.start..).is_none_or(|s| s.iter().take_while(|entry| same_run(entry, first)).count() != *count as usize)
            {
                return Err("select the start and full count of a contiguous training run".into());
            }
            if *increase && queue.len() >= 100 || !*increase && *count <= 1 {
                return Err("training run cannot exceed queue capacity or shrink below one".into());
            }
            Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun {
                owner: CountryId(owner),
                index: *index,
                count: *count,
                increase: *increase,
            })
        }
        Action::TrainingCancel { index, expected_day, expected_template_id } => {
            training_range(w, owner, *index, 1, *expected_day, *expected_template_id)?;
            Command::Economy(crate::sim::EconomyCommand::CancelTraining { owner: CountryId(owner), index: *index })
        }
        Action::TemplateCreate { draft: data } => {
            new_template_room(w, owner)?;
            let template = draft(w, data, false)?;
            validate_template(w, owner, &template, None)?;
            Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(owner), template })
        }
        Action::TemplateCopy { index, expected_template_id, name: label } => {
            new_template_room(w, owner)?;
            let source = template(w, owner, *index, *expected_template_id)?;
            let label = name(label)?;
            let mut copy = source.clone();
            copy.name = label.clone();
            validate_template(w, owner, &copy, None)?;
            Command::Army(crate::sim::ArmyCommand::CopyTemplate {
                owner: CountryId(owner),
                index: *index,
                expected: source.clone(),
                name: label,
            })
        }
        Action::TemplateUpdate { index, expected_template_id, draft: data } => {
            let old = template(w, owner, *index, *expected_template_id)?;
            let mut template = draft(w, data, old.is_army_hq)?;
            template.id = old.id;
            validate_template(w, owner, &template, Some(*index))?;
            Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index: *index, template })
        }
        Action::TemplateDelete { index, expected_template_id } => {
            template(w, owner, *index, *expected_template_id)?;
            Command::Army(crate::sim::ArmyCommand::DeleteTemplate { owner: CountryId(owner), index: *index })
        }
        Action::TemplateEquipment { index, expected_template_id, equipment, order, blocked, automatic, strict } => {
            let expected = template(w, owner, *index, *expected_template_id)?.clone();
            let kind = EquipmentType::from_id(equipment)
                .and_then(|kind| kind.kit_slot())
                .ok_or("equipment policy requires a land inventory category")?;
            aoww_core::sim::equipment_refit::set_equipment_priority(
                &mut w.clone(),
                CountryId(owner),
                *index,
                kind,
                order,
                blocked,
                *automatic,
                *strict,
            )?;
            Command::Army(crate::sim::ArmyCommand::SetTemplateEquipmentPriority {
                owner: CountryId(owner),
                index: *index,
                expected,
                kind,
                order: order.clone(),
                blocked: blocked.clone(),
                automatic: *automatic,
                strict: *strict,
            })
        }
        Action::TemplateEquipmentDesign { index, expected_template_id, equipment, design, automatic, strict } => {
            let expected = template(w, owner, *index, *expected_template_id)?.clone();
            let kind = EquipmentType::from_id(equipment)
                .and_then(|kind| kind.kit_slot())
                .ok_or("equipment policy requires a land inventory category")?;
            aoww_core::sim::equipment_refit::set_equipment_policy_mode(
                &mut w.clone(),
                CountryId(owner),
                *index,
                kind,
                *design,
                *automatic,
                *strict,
            )?;
            Command::Army(crate::sim::ArmyCommand::SetTemplateEquipmentPolicy {
                owner: CountryId(owner),
                index: *index,
                expected,
                kind,
                design: *design,
                automatic: *automatic,
                strict: *strict,
            })
        }
        Action::TemplateGarrison { index, expected_template_id } => {
            let template = template(w, owner, *index, *expected_template_id)?;
            if !crate::query::client::template_can_garrison(template) {
                return Err("mixed armor cannot be used as the garrison template".into());
            }
            Command::Army(crate::sim::ArmyCommand::SetGarrisonTemplate { owner: CountryId(owner), template: *index })
        }
        Action::DivisionsConvert { divisions, template: index, expected_template_id } => {
            template(w, owner, *index, *expected_template_id)?;
            army::selection(w, owner, divisions)?;
            aoww_core::sim::equipment_refit::convert_divisions(&mut w.clone(), CountryId(owner), *index, divisions)?;
            Command::Army(crate::sim::ArmyCommand::ConvertDivisions {
                owner: CountryId(owner),
                template: *index,
                divisions: divisions.clone(),
            })
        }
        _ => return Err("unknown recruitment or template action".into()),
    };
    // Void legacy handlers have extra domain gates (special forces, inventory,
    // active garrisons). Verify the requested state using their actual path.
    let mut preview = w.clone();
    let outcome = aoww_core::sim::world_commands::apply_commands(&mut preview, std::slice::from_ref(&command));
    if let Some((_, error)) = outcome.rejected.into_iter().next() {
        return Err(error.into());
    }
    let p_train = preview.training_state.training.get(c).map_or(0, Vec::len);
    let w_train = w.training_state.training.get(c).map_or(0, Vec::len);
    let p_tmpl = preview.training_state.templates.get(c).map_or(0, Vec::len);
    let w_tmpl = w.training_state.templates.get(c).map_or(0, Vec::len);
    let accepted = match &command {
        Command::Economy(crate::sim::EconomyCommand::Recruit { count, .. })
        | Command::Economy(crate::sim::EconomyCommand::RecruitColonial { count, .. }) => p_train == w_train + *count as usize,
        Command::Economy(crate::sim::EconomyCommand::ResizeTrainingRun { increase, .. }) => {
            if *increase {
                p_train == w_train + 1
            } else {
                p_train + 1 == w_train
            }
        }
        Command::Economy(crate::sim::EconomyCommand::CancelTraining { .. }) => p_train + 1 == w_train,
        Command::Army(crate::sim::ArmyCommand::CreateTemplate { .. }) | Command::Army(crate::sim::ArmyCommand::CopyTemplate { .. }) => {
            p_tmpl == w_tmpl + 1
        }
        Command::Army(crate::sim::ArmyCommand::UpdateTemplate { index, template, .. }) => {
            preview.training_state.templates.get(c).and_then(|ts| ts.get(*index as usize)) == Some(template)
        }
        Command::Army(crate::sim::ArmyCommand::DeleteTemplate { .. }) => p_tmpl + 1 == w_tmpl,
        Command::Army(crate::sim::ArmyCommand::SetGarrisonTemplate { template, .. }) => {
            preview.occupation.garrison_template.get(c).copied() == Some(*template)
        }
        _ => true,
    };
    if !accepted {
        return Err("operation rejected by special-force, equipment, manpower or active-template rules".into());
    }
    Ok(command)
}

fn support_names(template: &DivisionTemplate) -> Vec<&'static str> {
    let mut support = Vec::new();
    if template.support_artillery {
        support.push("artillery");
    }
    if template.engineer {
        support.push("engineer");
    }
    if template.recon {
        support.push("recon");
    }
    support.extend(DivisionTemplate::extra_support_names().filter(|name| template.has_extra_support(name)));
    support
}
fn template_row(w: &World, owner: u16, index: usize, template: &DivisionTemplate, kind: &str) -> Value {
    let mut editable = template.clone();
    let layout_error = editable.materialize_layout(&w.st.unit_data).err();
    let battalions=layout_error.is_none().then(||editable.line_layout.iter().enumerate().filter(|(_,code)|**code!=0).map(|(cell,code)|
        json!({"column":cell/5,"row":cell%5,"unit":DivisionTemplate::LINE_NAMES.get(*code as usize).copied().unwrap_or("invalid")})).collect::<Vec<_>>());
    let counts: BTreeMap<_, _> = crate::query::client::template_subunit_counts(template).into_iter().collect();
    let policies: Vec<_> = w
        .equipment
        .equipment_policies
        .iter()
        .filter(|p| p.owner == owner && p.template == template.id)
        .map(|p| {
            json!({"equipment_slot":p.kind,
        "equipment":EquipmentType::LAND.get(p.kind as usize).map(|kind|kind.id()),
        "order":p.order(),"blocked":p.blocked,"automatic":p.automatic,"strict":p.strict})
        })
        .collect();
    json!({"kind":kind,"owner":w.st.tags.get(owner as usize).map_or("", String::as_str),"template_index":index,"template_id":template.id,"name":template.name,
        "layout_source":if layout_error.is_some(){"unavailable"}else if template.line_layout.is_empty(){"aggregate_preview"}else{"saved"},"layout_error":layout_error,
        "battalions":battalions,"counts":counts,"support":support_names(template),"priority":template.priority,"foreign_equipment":template.foreign_equipment,
        "manpower":template.manpower_cost_from(&w.st.unit_data),"training_days":aoww_core::sim::division_template::country_training_days(w, owner as usize, template),
        "equipment":template.equipment_costs_from(&w.st.unit_data),"equipment_policies":policies,"garrison":w.occupation.garrison_template.get(owner as usize).copied().is_some_and(|g| g as usize == index)})
}

#[cfg(test)]
#[path = "recruitment_tests.rs"]
mod tests;

fn model_rows(w: &World, owner: u16) -> Vec<Value> {
    let c = owner as usize;
    let mut known = BTreeSet::new();
    known.extend(w.equipment.named_inventory.stock.get(c).into_iter().flat_map(|s| s.0.keys().copied()));
    known.extend(w.equipment.named_inventory.captured.get(c).into_iter().flat_map(|s| s.0.keys().copied()));
    for assignment in
        w.equipment.named_inventory.divisions.values().filter(|a| w.divisions.iter().any(|d| d.owner == owner && d.id == a.division))
    {
        known.extend(assignment.lots.0.keys().copied());
    }
    for entry in w.training_state.training.get(c).into_iter().flatten() {
        known.extend(entry.named_equipment.0.keys().copied());
    }
    for policy in w.equipment.equipment_policies.iter().filter(|p| p.owner == owner) {
        known.extend(policy.order());
        known.extend(policy.blocked.iter().copied());
    }
    let mut models: Vec<_> = w
        .equipment
        .equipment_designs
        .iter()
        .enumerate()
        .flat_map(|(creator, designs)| designs.iter().map(move |design| (creator, design)))
        .filter(|(creator, design)| (*creator == c && !design.retired) || known.contains(&design.id))
        .collect();
    models.sort_by_key(|(_, design)| design.id);
    models.into_iter().filter_map(|(creator,design)|{
        let kind=design.kind?.kit_slot()?;
        let templates:Vec<_>=w.training_state.templates.get(c).into_iter().flatten().enumerate().filter(|(index,t)|design.plan.complete&&(creator==c||t.foreign_equipment)
            &&crate::query::client::template_model_fits(w,owner,aoww_types::cast::to_u8(*index),kind,design.id)).map(|(index,_)|index).collect();
        Some(json!({"model":design.id,"name":design.name,"creator":w.st.tags.get(creator),"equipment":EquipmentType::LAND.get(kind).map_or("", |e| e.id()),
            "equipment_type":design.plan.equipment,"complete":design.plan.complete,"ready":aoww_core::sim::equipment_designs::design_technology_ready(w, aoww_types::CountryId(aoww_types::cast::to_u16(creator)),design),"created":design.ready,"obsolete":design.obsolete,
            "stock":w.equipment.named_inventory.stock.get(c).map_or(0, |s| s.count(design.id)),"captured":w.equipment.named_inventory.captured.get(c).map_or(0, |s| s.count(design.id)),"templates":templates}))
    }).collect()
}

pub(super) fn query(w: &World, owner: u16, topic: &str) -> Vec<Value> {
    let c = owner as usize;
    match topic {
        "templates"=>w.training_state.templates.get(c).into_iter().flatten().enumerate().map(|(i,t)|template_row(w,owner,i,t,"template")).collect(),
        "template_models"=>model_rows(w,owner),
        "template_units"=>DivisionTemplate::LINE_NAMES.get(1..).into_iter().flatten().copied().map(|name|(name,false))
            .chain(["artillery","engineer","recon"].into_iter().chain(DivisionTemplate::extra_support_names()).map(|name|(name,true)))
            .map(|(name,support)|json!({"unit":name,"support":support,"defined":w.st.unit_data.get(name).is_some(),
                "group":w.st.unit_data.get(name).map(|unit|unit.group.as_str()),"unlocked":w.st.unit_data.get(name).is_some_and(|unit|w.research.researched.get(c).is_some_and(|r|unit.ordinary_template_available(&w.st.tech,r,&w.st.installed_dlcs))),
                "active_declaration":w.st.unit_data.get(name).and_then(|unit|unit.active),"allow_in_army_hq":w.st.unit_data.get(name).and_then(|unit|unit.allow_in_army_hq),"allow_in_non_army_hq":w.st.unit_data.get(name).and_then(|unit|unit.allow_in_non_army_hq),
                "manpower":w.st.unit_data.get(name).map(|unit|unit.manpower),"training_days":w.st.unit_data.get(name).map(|unit|unit.training_time),
                "equipment":w.st.unit_data.get(name).map(|unit|&unit.need),"special_forces":w.st.unit_data.get(name).is_some_and(|unit|unit.special_forces)})).collect(),
        "recruitment"=>{
            let (special_forces, other_battalions) = aoww_core::sim::special_forces::special_forces_use(w, CountryId(owner));
            let training_len = w.training_state.training.get(c).map_or(0, Vec::len);
            let mut rows=vec![json!({"kind":"capacity","queued":training_len,"available":100usize.saturating_sub(training_len),
                "manpower":w.pools.manpower.get(c).copied().unwrap_or_default(),"manual":w.training_state.recruit_manual.get(c).copied().unwrap_or_default(),"day":w.day,
                "special_forces":special_forces,"other_battalions":other_battalions,
                "special_forces_cap":aoww_core::sim::special_forces::special_forces_cap_for(w, CountryId(owner), other_battalions)})];
            rows.extend(w.training_state.templates.get(c).into_iter().flatten().enumerate().map(|(i,t)|template_row(w,owner,i,t,"template")));
            for subject in 0..w.st.n_countries {
                if w.alive.get(subject).copied().unwrap_or(false)&&w.diplomacy.subjects.overlord.get(subject).copied().flatten()==Some(owner)&&crate::query::client::colonial_manpower_share(w,aoww_types::cast::to_u16(subject)).is_some_and(|share|share>0.0) {
                    rows.extend(w.training_state.templates.get(subject).into_iter().flatten().enumerate().map(|(i,t)|{
                        let mut row=template_row(w,aoww_types::cast::to_u16(subject),i,t,"colonial_template");
                        if let Some(obj) = row.as_object_mut() {
                            obj.insert("manpower_share".into(), json!(crate::query::client::colonial_manpower_share(w,aoww_types::cast::to_u16(subject))));
                        }
                        row
                    }));
                }
            }
            rows.extend((0..crate::query::client::state_count(w)).filter(|&state|aoww_core::sim::world_map_state::state_holder(w, state)==owner).map(|state|json!({"kind":"deployment_state","state":crate::query::client::state_inspection(w,state).map(|s|s.id)})));
            rows
        },
        "training"=>{
            let queue=w.training_state.training.get(c).map(Vec::as_slice).unwrap_or(&[]);let mut rows=Vec::new();let mut start=0;
            while let Some(first) = queue.get(start) {
                let count=queue.get(start..).map_or(0,|rest|rest.iter().take_while(|entry|same_run(entry,first)).count());
                let entries:Vec<_>=queue.get(start..start+count).into_iter().flatten().enumerate().map(|(offset,entry)|json!({"index":start+offset,
                    "days_left":entry.days_left,"started":entry.started,"equipment":entry.equipment,"subject_manpower":entry.subject_manpower})).collect();
                rows.push(json!({"kind":"run","index":start,"count":count,"expected_day":w.day,"template_index":first.template_id,
                    "template_id":w.training_state.templates.get(c).and_then(|t|t.get(first.template_id as usize)).map(|t|t.id),"priority":first.priority,
                    "state":crate::query::client::state_inspection(w,first.deploy_state as usize).map(|s|s.id),"subject":first.colonial_from.and_then(|subject|w.st.tags.get(subject as usize)),"entries":entries}));
                start+=count;
            }
            rows
        },
        _=>Vec::new(),
    }
}

#[cfg(all(test, feature = "real-data-tests"))]
#[path = "recruitment_hq_tests.rs"]
mod hq_template_tests;
