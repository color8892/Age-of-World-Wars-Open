//! App JSON actor routes; Core native query tests own render-free gameplay checks.
use super::*;
fn native() -> (World, u16, u8, Vec<usize>) {
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native HQ actor required");
    let owner = data.tag("GER").unwrap();
    let _ = crate::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetHumanCountry { owner: CountryId(owner) })],
    );
    let index = w.training_state.templates[owner as usize]
        .iter()
        .position(|t| {
            t.is_army_hq
                && !t.has_extra_support("hq_field_hospital")
                && (t.support_slots_used() as usize) < (w.st.defines.army_hq.support_width * w.st.defines.army_hq.support_height)
                && t.support_slots_used() < DivisionTemplate::SUPPORT_SLOTS
                && t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none()
        })
        .expect("native history HQ not synthetic actor");
    let techs: Vec<_> =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables_subunits.iter().any(|u| u == "hq_field_hospital"))
            .map(|(i, _)| i)
            .collect();
    assert!(!techs.is_empty());
    for &t in &techs {
        w.research.researched[owner as usize][t] = false;
    }
    w.experience.army_experience[owner as usize] = 100_000;
    (w, owner, index as u8, techs)
}
fn payload(t: &DivisionTemplate) -> TemplateDraft {
    let cells=t.line_layout.iter().enumerate().filter(|(_,code)|**code!=0).map(|(i,&code)|json!({"column":i/DivisionTemplate::LINE_ROWS,"row":i%DivisionTemplate::LINE_ROWS,"unit":DivisionTemplate::LINE_NAMES[code as usize]})).collect::<Vec<_>>();
    let mut support = support_names(t).into_iter().map(str::to_owned).collect::<Vec<_>>();
    support.push("hq_field_hospital".into());
    serde_json::from_value(json!({"name":"JSON native medical HQ","battalions":cells,"support":support,"priority":t.priority,"foreign_equipment":t.foreign_equipment})).unwrap()
}
#[test]
fn army_hq_hospital_json_update_copy_keeps_source_kind_and_denies_ordinary_and_locked() {
    let (mut w, owner, index, techs) = native();
    let original = w.training_state.templates[owner as usize][index as usize].clone();
    let draft = payload(&original);
    let action = Action::TemplateUpdate { index, expected_template_id: original.id, draft: draft.clone() };
    let before = crate::testkit::world_bytes(&w);
    assert!(plan(&w, owner, &action).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), before);
    for &t in &techs {
        w.research.researched[owner as usize][t] = true;
    }
    let command = plan(&w, owner, &action).expect("JSON updater must retain HQ identity before validating HQ-only cells");
    assert!(
        matches!(&command,Command::Army(crate::sim::ArmyCommand::UpdateTemplate{template,..}) if template.is_army_hq&&template.has_extra_support("hq_field_hospital"))
    );
    let cost = w.training_state.templates[owner as usize][index as usize].clone();
    let cp = w.experience.army_experience[owner as usize];
    let mut runtime = crate::player::Runtime::from_world(&w);
    let request: crate::player::ActionRequest = serde_json::from_value(
        json!({"command_id":"hq-update","player_revision":runtime.revision,"action":serde_json::to_value(action).unwrap()}),
    )
    .unwrap();
    let receipt = runtime.execute(&mut w, owner, &request).unwrap();
    assert_eq!(runtime.execute(&mut w, owner, &request).unwrap(), receipt);
    let updated = &w.training_state.templates[owner as usize][index as usize];
    assert!(updated.is_army_hq && updated.has_extra_support("hq_field_hospital"));
    assert!(w.experience.army_experience[owner as usize] < cp);
    assert_eq!(updated.id, cost.id);
    let len = w.training_state.templates[owner as usize].len();
    let copy = Action::TemplateCopy { index, expected_template_id: cost.id, name: "Copied JSON HQ".into() };
    let request: crate::player::ActionRequest = serde_json::from_value(
        json!({"command_id":"hq-copy","player_revision":runtime.revision,"action":serde_json::to_value(copy).unwrap()}),
    )
    .unwrap();
    runtime.execute(&mut w, owner, &request).unwrap();
    assert_eq!(w.training_state.templates[owner as usize].len(), len + 1);
    assert!(
        w.training_state.templates[owner as usize][len].is_army_hq
            && w.training_state.templates[owner as usize][len].has_extra_support("hq_field_hospital")
    );
    // Brand-new JSON ordinary draft cannot smuggle HQ-only units; no new DTO kind flag exists.
    let ordinary = w.training_state.templates[owner as usize].iter().find(|t| !t.is_army_hq && t.support_slots_used() < 5).unwrap();
    let mut bad = payload(ordinary);
    bad.name = "Illegal ordinary hospital".into();
    let denied = Action::TemplateCreate { draft: bad };
    crate::testkit::assert_world_unchanged!(w, assert!(plan(&w, owner, &denied).is_err()));
    let path = crate::testkit::TempSave::new("hq-json");
    crate::sim::save_state::save_to(&w, &path).unwrap();
    let raw = crate::save::read(&path).unwrap();
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, raw).expect("full Header validates player-created HQ edits");
    assert_eq!(crate::testkit::world_bytes(&w), crate::testkit::world_bytes(&loaded));
}
