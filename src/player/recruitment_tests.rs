//! Recruitment/template JSON transactions, queue identity and checkpoint receipts.
use super::*;
use crate::player::{ActionRequest, Query, Runtime, TemplateCell};
use crate::sim::CountryId;
use crate::sim::{Division, DivisionTemplate, NO_HOP, NONE, WarMode};
use std::sync::Arc;

fn fixture() -> (World, u16, u16) {
    let (mut w, data) = crate::testkit::coastal_world(WarMode::None);
    let owner = data.tag("GER").unwrap();
    let subject = data.tag("POL").unwrap();
    let st = Arc::get_mut(&mut w.st).unwrap();
    let units = Arc::make_mut(&mut st.unit_data);
    for name in DivisionTemplate::LINE_NAMES[1..]
        .iter()
        .copied()
        .chain(["artillery", "engineer", "recon"])
        .chain(DivisionTemplate::extra_support_names())
    {
        let support = !DivisionTemplate::LINE_NAMES.contains(&name);
        let mut unit = crate::units_data::SubUnit {
            name: name.into(),
            group: if support {
                "support"
            } else if name.contains("armor") {
                "armor"
            } else {
                "infantry"
            }
            .into(),
            is_support: support,
            special_forces: name == "marine",
            ..Default::default()
        };
        if name == "infantry" {
            unit.need.insert("infantry_equipment".into(), 100);
        }
        if name == "engineer" {
            unit.need.insert("support_equipment".into(), 30);
        }
        units.sub_units.insert(name.into(), unit);
    }
    st.autonomy_states.iter_mut().find(|t| t.id == "autonomy_puppet").unwrap().manpower_share = 0.75;
    for c in [owner, subject] {
        for template in &mut w.training_state.templates[c as usize] {
            *template = DivisionTemplate { id: template.id, name: template.name.clone(), infantry_battalions: 1, ..Default::default() };
        }
        w.training_state.training[c as usize].clear();
        w.equipment.stockpiles[c as usize] = [100_000; crate::sim::KINDS];
        w.pools.manpower[c as usize] = 1_000_000;
        w.experience.army_experience[c as usize] = 100_000;
        w.training_state.recruit_manual[c as usize] = false;
    }
    w.divisions = [(10, owner, 1), (11, owner, 2), (20, subject, 12)]
        .into_iter()
        .map(|(id, owner, loc)| Division {
            id,
            owner: aoww_types::CountryId(owner),
            loc,
            strength: 1000,
            org: 1000,
            army: NONE,
            front: aoww_types::CountryId(NONE),
            order: NO_HOP,
            ..Default::default()
        })
        .collect();
    w.session.human_country = Some(owner);
    (w, owner, subject)
}

fn data(name: &str, battalions: &[(&str, u8, u8)], support: &[&str]) -> TemplateDraft {
    TemplateDraft {
        name: name.into(),
        battalions: battalions.iter().map(|&(unit, column, row)| TemplateCell { unit: unit.into(), column, row }).collect(),
        support: support.iter().map(|name| (*name).into()).collect(),
        priority: DivisionTemplate::PRIORITY_NORMAL,
        foreign_equipment: false,
    }
}
fn execute(w: &mut World, runtime: &mut Runtime, owner: u16, action: Action) -> Value {
    let request = ActionRequest {
        command_id: format!("recruit-{}-{}", runtime.revision, runtime.cache.len()),
        player_revision: runtime.revision,
        action,
    };
    runtime.execute(w, owner, &request).unwrap()
}
fn reject(w: &mut World, runtime: &mut Runtime, owner: u16, action: Action) {
    let before = crate::testkit::world_bytes(w);
    let revision = runtime.revision;
    let request =
        ActionRequest { command_id: format!("recruit-{}-{}", runtime.revision, runtime.cache.len()), player_revision: revision, action };
    assert!(runtime.execute(w, owner, &request).is_err());
    assert_eq!(crate::testkit::world_bytes(w), before, "rejection changed persisted gameplay or journal");
    assert_eq!(runtime.revision, revision);
}
fn query_rows(w: &World, owner: u16, topic: &str) -> Value {
    crate::player::query(
        w,
        owner,
        w.session.player_command_journal.revision,
        &Query { topic: topic.into(), limit: Some(100), ..Default::default() },
        None,
    )
    .unwrap()
}

#[test]
fn player_template_create_copy_delete_dense_indices_and_stale_identity() {
    let (mut w, owner, _) = fixture();
    let c = owner as usize;
    let mut rt = Runtime::default();
    let count = w.training_state.templates[c].len();
    let created_id = w.training_state.next_template_id;
    let xp = w.experience.army_experience[c];
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"create-json-template","player_revision":0,
        "action":{"kind":"template_create","draft":{"name":"Support infantry","battalions":[{"column":0,"row":0,"unit":"infantry"}],"support":["engineer"]}}})).unwrap();
    rt.execute(&mut w, owner, &request).unwrap();
    assert_eq!(w.training_state.templates[c].len(), count + 1);
    assert_eq!(w.training_state.templates[c][count].id, created_id);
    assert_eq!(w.training_state.templates[c][count].line_layout.len(), 25);
    assert_eq!(w.experience.army_experience[c], xp - w.st.defines.division_support_cost_xp * 100);
    let before_copy = w.training_state.templates[c][count].clone();
    let copied_id = w.training_state.next_template_id;
    let xp = w.experience.army_experience[c];
    execute(&mut w, &mut rt, owner, Action::TemplateCopy { index: count as u8, expected_template_id: created_id, name: "Copy".into() });
    assert_eq!(w.experience.army_experience[c], xp);
    assert_eq!(w.training_state.templates[c][count + 1].line_layout, before_copy.line_layout);
    assert_eq!(w.training_state.templates[c][count + 1].id, copied_id);
    execute(&mut w, &mut rt, owner, Action::TemplateDelete { index: count as u8, expected_template_id: created_id });
    assert_eq!(w.training_state.templates[c][count].id, copied_id);
    reject(&mut w, &mut rt, owner, Action::TemplateCopy { index: count as u8, expected_template_id: created_id, name: "Stale".into() });
    reject(&mut w, &mut rt, owner, Action::TemplateDelete { index: 0, expected_template_id: 0 });
    execute(&mut w, &mut rt, owner, Action::TemplateGarrison { index: count as u8, expected_template_id: copied_id });
    assert_eq!(w.occupation.garrison_template[c], count as u8);
    w.occupation.garrison_manpower[c] = 1000;
    reject(&mut w, &mut rt, owner, Action::TemplateDelete { index: count as u8, expected_template_id: copied_id });
}

#[test]
fn player_template_validation_tech_xp_layout_support_and_id_capacity() {
    let (mut w, owner, _) = fixture();
    let c = owner as usize;
    let mut rt = Runtime::default();
    for draft in [
        data("", &[("infantry", 0, 0)], &[]),
        data("Duplicate", &[("infantry", 0, 0), ("infantry", 0, 0)], &[]),
        data("Outside", &[("infantry", 5, 0)], &[]),
        data("Mixed", &[("infantry", 0, 0), ("light_armor", 0, 1)], &[]),
        data("Support", &[("infantry", 0, 0)], &["recon", "mot_recon"]),
        data("Duplicate support", &[("infantry", 0, 0)], &["engineer", "engineer"]),
        data("Six support", &[("infantry", 0, 0)], &["engineer", "artillery", "recon", "anti_air", "anti_tank", "field_hospital"]),
    ] {
        reject(&mut w, &mut rt, owner, Action::TemplateCreate { draft });
    }
    let tech = Arc::make_mut(&mut Arc::get_mut(&mut w.st).unwrap().tech);
    let index = tech.techs.len();
    tech.techs.push(crate::tech::Technology { id: "marine_gate".into(), enables_subunits: vec!["marine".into()], ..Default::default() });
    for researched in &mut w.research.researched {
        researched.resize(index + 1, false);
    }
    let marine = data("Marine", &[("marine", 0, 0)], &[]);
    reject(&mut w, &mut rt, owner, Action::TemplateCreate { draft: marine.clone() });
    w.research.researched[c][index] = true;
    w.experience.army_experience[c] = 0;
    reject(&mut w, &mut rt, owner, Action::TemplateCreate { draft: marine.clone() });
    w.experience.army_experience[c] = 100_000;
    execute(&mut w, &mut rt, owner, Action::TemplateCreate { draft: marine });
    w.training_state.next_template_id = u32::MAX;
    reject(&mut w, &mut rt, owner, Action::TemplateCopy { index: 0, expected_template_id: 0, name: "Overflow".into() });
    assert!(serde_json::from_value::<TemplateDraft>(json!({"name":"x","battalions":[],"id":999})).is_err());
    assert!(serde_json::from_value::<TemplateCell>(json!({"column":0,"row":0,"unit":"infantry","count":2})).is_err());
}

#[test]
fn player_template_conversion_and_in_use_edit_are_transactional() {
    let (mut w, owner, subject) = fixture();
    let c = owner as usize;
    let mut rt = Runtime::default();
    let index = w.training_state.templates[c].len() as u8;
    let id = w.training_state.next_template_id;
    execute(&mut w, &mut rt, owner, Action::TemplateCreate { draft: data("Double", &[("infantry", 0, 0), ("infantry", 0, 1)], &[]) });
    w.equipment.stockpiles[c][0] = 199;
    reject(&mut w, &mut rt, owner, Action::DivisionsConvert { divisions: vec![10, 20], template: index, expected_template_id: id });
    reject(&mut w, &mut rt, owner, Action::DivisionsConvert { divisions: vec![10, 11], template: index, expected_template_id: id + 1 });
    assert_eq!(w.divisions.iter().find(|d| d.id == 20).unwrap().owner, subject);
    let manpower = w.pools.manpower[c];
    // Default sub-units cost 1,000 men each. Refitting preserves the existing
    // personnel instead of filling the larger template from the national pool.
    assert_eq!(w.st.unit_data.get("infantry").unwrap().manpower, 1000);
    assert_eq!(w.training_state.templates[c][0].manpower_cost_from(&w.st.unit_data), 1000);
    assert_eq!(w.training_state.templates[c][index as usize].manpower_cost_from(&w.st.unit_data), 2000);
    assert_eq!(w.training_state.templates[c][index as usize].equipment_costs_from(&w.st.unit_data)[0], 200);
    let preview = crate::query::designers::DesignerQueries::new(&w, owner)
        .division_refit_preview(0, &w.training_state.templates[c][index as usize])
        .unwrap();
    assert_eq!((preview.divisions, preview.personnel_shortage, preview.manpower_returned), (2, 2000, 0));
    let initial_rifles = w.equipment.stockpiles[c][0]
        + w.divisions
            .iter()
            .filter(|d| d.owner == owner)
            .map(|d| aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[0])
            .sum::<i64>();
    assert_eq!(initial_rifles, 399);
    let revision = rt.revision;
    let request = ActionRequest {
        command_id: "short-rifle-conversion".into(),
        player_revision: revision,
        action: Action::DivisionsConvert { divisions: vec![11, 10], template: index, expected_template_id: id },
    };
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    assert_eq!(receipt["accepted"], true);
    assert_eq!(receipt["command_id"], request.command_id);
    assert_eq!(receipt["action"]["kind"], "divisions_convert");
    assert_eq!(receipt["action"]["template"], index);
    assert_eq!(receipt["action"]["expected_template_id"], id);
    assert_eq!(receipt["player_revision"], revision + 1);
    assert_eq!(rt.revision, revision + 1);
    assert_eq!(w.session.player_command_journal.revision, revision + 1);
    assert_eq!(w.equipment.stockpiles[c][0], 199);
    assert_eq!(w.pools.manpower[c], manpower);
    assert_eq!(w.training_state.templates[c][index as usize].id, id);
    for division in [10, 11] {
        let d = w.divisions.iter().find(|d| d.id == division).unwrap();
        assert_eq!((d.template_id, d.strength), (index, 500));
        let full_men = w.training_state.templates[c][index as usize].manpower_cost_from(&w.st.unit_data);
        let retained_men = full_men * d.strength as i64 / 1000;
        assert_eq!(retained_men, 1000);
        assert_eq!(full_men - retained_men, 1000);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_required(&w, d)[0], 100);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[0], 100);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[0], 0);
    }
    assert_eq!(
        w.equipment.stockpiles[c][0]
            + w.divisions
                .iter()
                .filter(|d| d.owner == owner)
                .map(|d| aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[0])
                .sum::<i64>(),
        initial_rifles
    );
    crate::testkit::assert_world_unchanged!(w, assert_eq!(rt.execute(&mut w, owner, &request).unwrap(), receipt));
    assert_eq!(rt.revision, revision + 1);
    reject(&mut w, &mut rt, owner, Action::TemplateDelete { index, expected_template_id: id });
    let larger = data("Triple", &[("infantry", 0, 0), ("infantry", 0, 1), ("infantry", 0, 2)], &[]);
    reject(&mut w, &mut rt, owner, Action::TemplateUpdate { index, expected_template_id: id + 1, draft: larger.clone() });
    let draft = draft(&w, &larger, false).unwrap();
    assert_eq!(draft.manpower_cost_from(&w.st.unit_data), 3000);
    let preview = crate::query::designers::DesignerQueries::new(&w, owner).division_refit_preview(index, &draft).unwrap();
    assert_eq!((preview.divisions, preview.personnel_shortage, preview.manpower_returned), (2, 4002, 2));
    let revision = rt.revision;
    let receipt = execute(&mut w, &mut rt, owner, Action::TemplateUpdate { index, expected_template_id: id, draft: larger });
    assert_eq!(receipt["accepted"], true);
    assert_eq!(receipt["action"]["kind"], "template_update");
    assert_eq!(receipt["action"]["expected_template_id"], id);
    assert_eq!(receipt["player_revision"], revision + 1);
    assert_eq!(rt.revision, revision + 1);
    assert_eq!(w.session.player_command_journal.revision, revision + 1);
    assert_eq!(w.training_state.templates[c][index as usize].id, id);
    assert_eq!(w.training_state.templates[c][index as usize].infantry_battalions, 3);
    assert_eq!(w.training_state.templates[c][index as usize].manpower_cost_from(&w.st.unit_data), 3000);
    assert_eq!(w.training_state.templates[c][index as usize].equipment_costs_from(&w.st.unit_data)[0], 300);
    // 333/1000 of a 3,000-man template represents 999 men and 99 rifles.
    // Return each division's integer residual; neither men nor gear disappear.
    assert_eq!(w.equipment.stockpiles[c][0], 201);
    assert_eq!(w.pools.manpower[c], manpower + 2);
    for division in [10, 11] {
        let d = w.divisions.iter().find(|d| d.id == division).unwrap();
        assert_eq!((d.template_id, d.strength), (index, 333));
        let full_men = w.training_state.templates[c][index as usize].manpower_cost_from(&w.st.unit_data);
        let retained_men = full_men * d.strength as i64 / 1000;
        assert_eq!(retained_men, 999);
        assert_eq!(full_men - retained_men, 2001);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_required(&w, d)[0], 99);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[0], 99);
        assert_eq!(aoww_core::sim::equipment_readiness::division_equipment_missing(&w, d)[0], 0);
    }
    assert_eq!(w.pools.manpower[c] + 2 * 999, manpower + 2 * 1000);
    assert_eq!(
        w.equipment.stockpiles[c][0]
            + w.divisions
                .iter()
                .filter(|d| d.owner == owner)
                .map(|d| aoww_core::sim::equipment_readiness::division_equipment_held(&w, d)[0])
                .sum::<i64>(),
        initial_rifles
    );
    reject(&mut w, &mut rt, owner, Action::TemplateDelete { index, expected_template_id: id });
}

#[test]
fn player_training_capacity_public_location_priority_and_stale_guards() {
    let (mut w, owner, _) = fixture();
    let c = owner as usize;
    let mut rt = Runtime::default();
    let id = w.training_state.templates[c][0].id;
    execute(&mut w, &mut rt, owner, Action::Recruit { template: 0, expected_template_id: id, count: 2, subject: None });
    let day = w.day;
    reject(&mut w, &mut rt, owner, Action::Recruit { template: 0, expected_template_id: id, count: 99, subject: None });
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 1, count: 1, expected_day: day, expected_template_id: id, increase: true },
    );
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingPriority { index: 0, count: 3, expected_day: day, expected_template_id: id, priority: 2 },
    );
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingPriority { index: 0, count: 2, expected_day: day, expected_template_id: id, priority: 2 },
    );
    let state =
        (0..crate::query::client::state_count(&w)).find(|&s| aoww_core::sim::world_map_state::state_holder(&w, s) == owner).unwrap();
    let public = crate::query::client::state_inspection(&w, state).unwrap().id;
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingLocation { index: 0, count: 2, expected_day: day, expected_template_id: id, state: public },
    );
    assert!(w.training_state.training[c].iter().all(|t| t.priority == 2 && t.deploy_state == state as u32));
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 0, count: 2, expected_day: day, expected_template_id: id, increase: true },
    );
    assert_eq!(w.training_state.training[c].len(), 3);
    assert!(!w.training_state.training[c][2].started);
    assert_eq!(w.training_state.training[c][2].equipment, [0; crate::sim::KINDS]);
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 0, count: 3, expected_day: day, expected_template_id: id, increase: false },
    );
    let before = crate::testkit::world_bytes(&w);
    let rows = query_rows(&w, owner, "training");
    assert_eq!(rows["items"][0]["count"], 2);
    assert_eq!(rows["items"][0]["state"], public);
    assert_eq!(crate::testkit::world_bytes(&w), before);
    w.day += 1;
    reject(&mut w, &mut rt, owner, Action::TrainingCancel { index: 0, expected_day: day, expected_template_id: id });
    let day = w.day;
    execute(&mut w, &mut rt, owner, Action::TrainingCancel { index: 0, expected_day: day, expected_template_id: id });
    assert_eq!(w.training_state.training[c].len(), 1);
}

#[test]
fn player_colonial_recruitment_source_runs_refunds_and_core_atomic_refusal() {
    let (mut w, owner, subject) = fixture();
    let c = owner as usize;
    let s = subject as usize;
    let mut rt = Runtime::default();
    w.diplomacy.subjects.overlord[s] = Some(owner);
    w.diplomacy.subjects.autonomy_state[s] = "autonomy_puppet".into();
    // Every batch of commands ends with the day's order planning; settle it first so only the
    // refused commands themselves are compared.
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template: 0, count: 0 })],
    );
    let before = crate::testkit::world_bytes(&w);
    for count in [0, 1] {
        if count == 1 {
            let st = Arc::get_mut(&mut w.st).unwrap();
            Arc::make_mut(&mut st.unit_data).sub_units.get_mut("infantry").unwrap().special_forces = true;
            let defines = Arc::make_mut(&mut st.defines);
            defines.special_forces_cap_min = 0.0;
            defines.special_forces_cap_base = 0.0;
        }
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Economy(crate::sim::EconomyCommand::RecruitColonial {
                owner: CountryId(owner),
                subject: CountryId(subject),
                template: 0,
                count,
            })],
        );
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Economy(crate::sim::EconomyCommand::Recruit { owner: CountryId(owner), template: 0, count })],
        );
        assert_eq!(crate::testkit::world_bytes(&w), before, "rejected raw command created a template or switched recruitment mode");
    }
    let st = Arc::get_mut(&mut w.st).unwrap();
    Arc::make_mut(&mut st.unit_data).sub_units.get_mut("infantry").unwrap().special_forces = false;
    let id = w.training_state.templates[s][0].id;
    let count = w.training_state.templates[c].len();
    execute(&mut w, &mut rt, owner, Action::Recruit { template: 0, expected_template_id: id, count: 2, subject: Some("POL".into()) });
    assert_eq!(w.training_state.templates[c].len(), count + 1);
    let copied_id = w.training_state.templates[c][count].id;
    let mut domestic = w.training_state.training[c][0].clone();
    domestic.colonial_from = None;
    w.training_state.training[c].insert(0, domestic);
    let rows = query_rows(&w, owner, "training");
    assert_eq!(rows["total"], 2);
    assert_eq!(rows["items"][1]["subject"], "POL");
    let day = w.day;
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingPriority { index: 0, count: 2, expected_day: day, expected_template_id: copied_id, priority: 2 },
    );
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 1, count: 2, expected_day: day, expected_template_id: copied_id, increase: true },
    );
    assert_eq!(w.training_state.training[c][3].colonial_from, Some(subject));
    let mp = w.training_state.templates[c][count].manpower_cost_from(&w.st.unit_data);
    let from_subject = mp * 3 / 4;
    w.training_state.training[c][3].started = true;
    w.training_state.training[c][3].subject_manpower = from_subject;
    w.training_state.training[c][3].equipment[0] = 8;
    let (master_mp, subject_mp, rifles) = (w.pools.manpower[c], w.pools.manpower[s], w.equipment.stockpiles[c][0]);
    w.pools.manpower[s] = i64::MAX;
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 1, count: 3, expected_day: day, expected_template_id: copied_id, increase: false },
    );
    w.pools.manpower[s] = subject_mp;
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TrainingResize { index: 1, count: 3, expected_day: day, expected_template_id: copied_id, increase: false },
    );
    assert_eq!(w.pools.manpower[c], master_mp + mp - from_subject);
    assert_eq!(w.pools.manpower[s], subject_mp + from_subject);
    assert_eq!(w.equipment.stockpiles[c][0], rifles + 8);
    execute(&mut w, &mut rt, owner, Action::Recruit { template: 0, expected_template_id: id, count: 1, subject: Some("POL".into()) });
    assert_eq!(w.training_state.templates[c].len(), count + 1, "accepted later requests reuse the same subject template");
}

#[test]
fn player_recruitment_queries_and_checkpoint_replay_preserve_queue() {
    let (mut w, owner, subject) = fixture();
    let c = owner as usize;
    let mut rt = Runtime::default();
    let before = crate::testkit::world_bytes(&w);
    let templates = query_rows(&w, owner, "templates");
    assert!(templates["items"].as_array().unwrap().iter().all(|row| row["owner"] == "GER" && row["layout_source"] == "aggregate_preview"));
    assert_eq!(templates["items"][0]["battalions"][0]["unit"], "infantry");
    query_rows(&w, owner, "template_units");
    query_rows(&w, owner, "template_models");
    query_rows(&w, owner, "recruitment");
    assert_eq!(crate::testkit::world_bytes(&w), before);
    w.diplomacy.subjects.overlord[subject as usize] = Some(owner);
    w.diplomacy.subjects.autonomy_state[subject as usize] = "autonomy_puppet".into();
    let rows = query_rows(&w, owner, "recruitment");
    assert!(rows["items"].as_array().unwrap().iter().any(|r| r["kind"] == "colonial_template" && r["owner"] == "POL"));
    let request: ActionRequest = serde_json::from_value(json!({"command_id":"recruit-before-checkpoint","player_revision":0,
        "action":{"kind":"recruit","template":0,"expected_template_id":w.training_state.templates[c][0].id,"count":2}}))
    .unwrap();
    let receipt = rt.execute(&mut w, owner, &request).unwrap();
    let path = crate::testkit::TempSave::new("v140-recruitment");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut restored = w.clone();
    restored.training_state.training[c].clear();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(restored.training_state.training[c].len(), 2);
    let before = crate::testkit::world_bytes(&restored);
    let mut restarted = Runtime::from_world(&restored);
    assert_eq!(restarted.execute(&mut restored, owner, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&restored), before);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed game data")]
fn player_real_template_policy_copy_training_conversion_and_refund() {
    let (mut w, data) = crate::testkit::real_world(WarMode::None).unwrap();
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    w.session.human_country = Some(owner);
    w.research.researched[c].fill(true);
    w.experience.army_experience[c] = 100_000;
    // Base rifles normally remain anonymous; explicitly grant two fixture
    // variants through the real effect and the installed equipment definition.
    let script = crate::pdx::Script::from_block(
        &crate::pdx::parse(r#"create_equipment_variant = { name = "JSON rifle" type = infantry_equipment_1 allow_without_tech = yes }"#).0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, owner);
    let model = w.equipment.equipment_designs[c].last().unwrap().id;
    let foreign_owner = data.tag("POL").unwrap();
    let script = crate::pdx::Script::from_block(
        &crate::pdx::parse(
            r#"create_equipment_variant = { name = "JSON foreign rifle" type = infantry_equipment_1 allow_without_tech = yes }"#,
        )
        .0,
        &Default::default(),
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &script, foreign_owner);
    let foreign = w.equipment.equipment_designs[foreign_owner as usize].last().unwrap().id;
    assert_eq!(w.equipment.equipment_designs[c].last().unwrap().kind, Some(EquipmentType::InfantryWeapons));
    assert!(w.equipment.equipment_designs[c].last().unwrap().plan.complete);
    // An infantry template some German division actually uses.
    let source = w
        .divisions
        .iter()
        .filter(|d| d.owner == owner && d.strength > 0)
        .map(|d| d.template_id)
        .find(|&t| w.training_state.templates[c].get(t as usize).is_some_and(|t| t.infantry_battalions > 0))
        .unwrap();
    let source_id = w.training_state.templates[c][source as usize].id;
    let index = w.training_state.templates[c].len() as u8;
    let mut rt = Runtime::default();
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TemplateCopy { index: source, expected_template_id: source_id, name: "JSON actual infantry".into() },
    );
    let id = w.training_state.templates[c][index as usize].id;
    assert_eq!(w.training_state.templates[c][index as usize].line_layout, w.training_state.templates[c][source as usize].line_layout);
    let models = crate::player::query(
        &w,
        owner,
        rt.revision,
        &Query { topic: "template_models".into(), search: "JSON rifle".into(), limit: Some(100), ..Default::default() },
        None,
    )
    .unwrap();
    assert!(
        models["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["model"] == model && row["templates"].as_array().unwrap().contains(&json!(index)))
    );
    let before = crate::testkit::world_bytes(&w);
    assert!(!model_rows(&w, owner).iter().any(|row| row["model"] == foreign));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    w.equipment.captured[c][0] += 1;
    w.equipment.named_inventory.captured[c].0.insert(foreign, 1);
    assert!(model_rows(&w, owner).iter().any(|row| row["model"] == foreign && row["captured"] == 1));
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::TemplateEquipment {
            index,
            expected_template_id: id,
            equipment: "infantry_weapons".into(),
            order: vec![model],
            blocked: Vec::new(),
            automatic: true,
            strict: true,
        },
    );
    let policy_copy = w.training_state.templates[c].len() as u8;
    execute(&mut w, &mut rt, owner, Action::TemplateCopy { index, expected_template_id: id, name: "JSON policy copy".into() });
    let copy_id = w.training_state.templates[c][policy_copy as usize].id;
    assert!(
        w.equipment.equipment_policies.iter().any(|p| p.template == copy_id && p.owner == owner && p.order() == vec![model] && p.strict)
    );
    reject(
        &mut w,
        &mut rt,
        owner,
        Action::TemplateEquipment {
            index,
            expected_template_id: id,
            equipment: "infantry_weapons".into(),
            order: vec![model],
            blocked: vec![model],
            automatic: true,
            strict: true,
        },
    );
    w.equipment.stockpiles[c] = [1_000_000; crate::sim::KINDS];
    w.pools.manpower[c] = 10_000_000;
    let equipment = w.equipment.equipment_designs[c].iter().find(|d| d.id == model).unwrap().plan.equipment.clone();
    let name = w.equipment.equipment_designs[c].iter().find(|d| d.id == model).unwrap().name.clone();
    let need = w.training_state.templates[c][index as usize].equipment_costs_from(&w.st.unit_data)[0];
    // Strict policies require identified rifles for both the conversion and
    // training; anonymous stock cannot satisfy them. Leave room for daily draws.
    aoww_core::sim::equipment_inventory::change_named_stock(&mut w, CountryId(owner), CountryId(owner), &equipment, &name, 1_000_000)
        .unwrap();
    let division = w.divisions.iter().find(|d| d.owner == owner && d.template_id == source && d.strength > 0).unwrap().id;
    execute(
        &mut w,
        &mut rt,
        owner,
        Action::DivisionsConvert { divisions: vec![division], template: policy_copy, expected_template_id: copy_id },
    );
    assert_eq!(w.divisions.iter().find(|d| d.id == division).unwrap().template_id, policy_copy);
    w.training_state.training[c].clear();
    execute(&mut w, &mut rt, owner, Action::Recruit { template: index, expected_template_id: id, count: 1, subject: None });
    aoww_core::sim::world_day::step_day(&mut w);
    assert!(w.training_state.training[c][0].started);
    assert_eq!(w.training_state.training[c][0].named_equipment.count(model), need);
    let before = w.equipment.named_inventory.stock[c].count(model);
    let day = w.day;
    execute(&mut w, &mut rt, owner, Action::TrainingCancel { index: 0, expected_day: day, expected_template_id: id });
    assert_eq!(w.equipment.named_inventory.stock[c].count(model), before + need);
    let rows = query_rows(&w, owner, "templates");
    assert!(
        rows["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["template_id"] == copy_id && r["equipment_policies"][0]["order"] == json!([model]))
    );
}
