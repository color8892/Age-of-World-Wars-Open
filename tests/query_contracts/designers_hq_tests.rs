//! Native HQ actor, actual designer query and World command acceptance.
use crate::query::designers::{DesignerQueries, DivisionDesignerQueries, DivisionSnapshotQueries, SUPPORT_NAMES, division_toggle_support};
use aoww_commands::Command;
use aoww_core::sim::DivisionTemplate;
use aoww_core::sim::{WarMode, World};
use aoww_types::CountryId;
fn setup() -> (World, &'static aoww_core::game_data::GameData, u16, u8, usize, Vec<usize>) {
    let (mut w, data) = aoww_core::testkit::real_world(WarMode::None).expect("native HQ data required");
    let owner = data.tag("GER").unwrap();
    let index = w.training_state.templates[owner as usize]
        .iter()
        .position(|t| {
            t.is_army_hq
                && !t.has_extra_support("hq_field_hospital")
                && (t.support_slots_used() as usize) < (w.st.defines.army_hq.support_width * w.st.defines.army_hq.support_height)
                && t.support_slots_used() < DivisionTemplate::SUPPORT_SLOTS
                && t.hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none()
        })
        .expect("native history must provide an editable GER HQ; do not inject one");
    let support = SUPPORT_NAMES.iter().position(|s| *s == "hq_field_hospital").unwrap();
    let techs: Vec<_> =
        w.st.tech
            .techs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enables_subunits.iter().any(|u| u == "hq_field_hospital"))
            .map(|(i, _)| i)
            .collect();
    assert!(!techs.is_empty(), "native hospital research declaration required");
    for &tech in &techs {
        w.research.researched[owner as usize][tech] = false;
    }
    w.experience.army_experience[owner as usize] = 100_000;
    (w, data, owner, u8::try_from(index).unwrap(), support, techs)
}
fn choice(w: &World, owner: u16, draft: &DivisionTemplate, source: u8, support: usize) -> crate::view::designers::SupportChoice {
    DivisionDesignerQueries::new(
        &w.st.unit_data,
        &w.training_state.templates[owner as usize],
        &w.st.defines,
        w.experience.army_experience[owner as usize],
        &w.st.tech,
        &w.research.researched[owner as usize],
        Some(DesignerQueries::new(w, owner)),
    )
    .support_choice(draft, Some(source), support)
}
fn save(w: &World) -> Vec<u8> {
    let p = aoww_core::testkit::TempSave::new("hq-template");
    aoww_core::sim::save_state::save_to(w, &p).expect("HQ state must satisfy full Header writer");
    aoww_core::save::read(&p).unwrap()
}
fn equal(a: &World, b: &World) {
    assert_eq!(aoww_core::sim::world_day::checksum(a), aoww_core::sim::world_day::checksum(b));
    assert_eq!(aoww_core::testkit::world_bytes(a), aoww_core::testkit::world_bytes(b));
    assert_eq!(save(a), save(b));
}
#[test]
fn army_hq_hospital_native_designer_query_command_research_and_identity_are_atomic() {
    let (mut w, data, owner, index, support, techs) = setup();
    let original = w.training_state.templates[owner as usize][index as usize].clone();
    assert!(!choice(&w, owner, &original, index, support).allowed);
    let mut ungated_native = 0;
    for (name, count) in original.sub_units().into_iter().filter(|(_, count)| *count > 0) {
        let unit = w.st.unit_data.get(name).unwrap();
        if !w.st.tech.techs.iter().any(|t| t.enables_subunits.iter().any(|u| u == name)) {
            assert!(
                unit.hq_template_available(&w.st.tech, &w.research.researched[owner as usize], &w.st.installed_dlcs),
                "native HQ component without declared tech prerequisite remains available: {name} ({count})"
            );
            ungated_native += 1;
        }
    }
    assert!(ungated_native > 0, "native HQ must exercise no-declared-enable semantics");
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(owner));
    assert!(!DivisionSnapshotQueries::new(&w, &snap, data, owner).support_edit_unlocked(&original, Some(index), support));
    let mut edited = original.clone();
    assert!(division_toggle_support(&mut edited, support));
    assert!(edited.is_army_hq && edited.has_extra_support("hq_field_hospital"));
    let before = save(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: edited.clone() })],
    );
    assert_eq!(save(&w), before, "locked hospital must not charge XP or alter state");
    for &tech in &techs {
        w.research.researched[owner as usize][tech] = true;
    }
    assert!(choice(&w, owner, &original, index, support).allowed);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(owner));
    assert!(DivisionSnapshotQueries::new(&w, &snap, data, owner).support_edit_unlocked(&original, Some(index), support));
    let cost =
        edited.save_xp_cost(&w.training_state.templates[owner as usize], Some(index as usize), &w.st.defines).unwrap().saturating_mul(100);
    assert!(cost > 0);
    let cp = w.experience.army_experience[owner as usize];
    w.experience.army_experience[owner as usize] = 0;
    let no_xp = save(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: edited.clone() })],
    );
    assert_eq!(save(&w), no_xp, "insufficient XP must reject atomically");
    w.experience.army_experience[owner as usize] = cp;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: edited.clone() })],
    );
    assert_eq!(w.experience.army_experience[owner as usize], cp - cost);
    assert!(w.training_state.templates[owner as usize][index as usize].is_army_hq);
    assert!(w.training_state.templates[owner as usize][index as usize].has_extra_support("hq_field_hospital"));
    assert!(
        w.training_state.templates[owner as usize][index as usize].hq_requirements_error(&w.st.unit_data, &w.st.defines.army_hq).is_none()
    );
    let mut demoted = edited.clone();
    demoted.is_army_hq = false;
    let before = save(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: demoted })],
    );
    assert_eq!(save(&w), before, "cannot drop HQ identity by edit");
    let ordinary = w.training_state.templates[owner as usize].iter().position(|t| !t.is_army_hq && t.support_slots_used() < 5).unwrap();
    let ordinary_template = w.training_state.templates[owner as usize][ordinary].clone();
    assert!(!choice(&w, owner, &ordinary_template, ordinary as u8, support).allowed);
    let mut illicit = ordinary_template.clone();
    illicit.is_army_hq = true;
    let before = save(&w);
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index: ordinary as u8, template: illicit })],
    );
    assert_eq!(save(&w), before, "ordinary edit cannot become HQ");
    let mut illicit = ordinary_template;
    assert!(division_toggle_support(&mut illicit, support));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index: ordinary as u8, template: illicit })],
    );
    assert_eq!(save(&w), before, "ordinary HQ-only support rejected");
    // A declared unlock gates additions, never invalidates retained native HQ content.
    for &tech in &techs {
        w.research.researched[owner as usize][tech] = false;
    }
    let retained = w.training_state.templates[owner as usize][index as usize].clone();
    assert!(choice(&w, owner, &retained, index, support).allowed);
    let snap = crate::query::take_snapshot_for(&aoww::query::RULES, &w, Some(owner));
    assert!(DivisionSnapshotQueries::new(&w, &snap, data, owner).support_edit_unlocked(&retained, Some(index), support));
    let mut renamed = retained;
    renamed.name = "Retained hospital after research loss".into();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: renamed })],
    );
    assert_eq!(w.training_state.templates[owner as usize][index as usize].name, "Retained hospital after research loss");
    for &tech in &techs {
        w.research.researched[owner as usize][tech] = true;
    }
    let hospital = w.st.unit_data.get("hq_field_hospital").unwrap();
    assert!(!hospital.required_dlc.is_empty(), "native hospital must declare a DLC prerequisite");
    assert!(hospital.hq_template_available(&w.st.tech, &w.research.researched[owner as usize], &w.st.installed_dlcs));
    let none = std::collections::HashSet::new();
    assert!(
        !hospital.hq_template_available(&w.st.tech, &w.research.researched[owner as usize], &none),
        "DLC alone must reject an otherwise researched hospital"
    );
    // The same draft used by GUI Save Copy keeps its HQ type on CreateTemplate.
    let mut copy = edited;
    copy.name = "Native hospital HQ copy".into();
    let count = w.training_state.templates[owner as usize].len();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::CreateTemplate { owner: CountryId(owner), template: copy })],
    );
    assert_eq!(w.training_state.templates[owner as usize].len(), count + 1);
    assert!(
        w.training_state.templates[owner as usize][count].is_army_hq
            && w.training_state.templates[owner as usize][count].has_extra_support("hq_field_hospital")
    );
}
#[test]
fn army_hq_hospital_native_full_header_reader_one_eight_continuation() {
    let (mut w, _, owner, index, support, techs) = setup();
    for &tech in &techs {
        w.research.researched[owner as usize][tech] = true;
    }
    let mut edited = w.training_state.templates[owner as usize][index as usize].clone();
    assert!(choice(&w, owner, &edited, index, support).allowed);
    assert!(division_toggle_support(&mut edited, support));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(aoww_commands::ArmyCommand::UpdateTemplate { owner: CountryId(owner), index, template: edited })],
    );
    assert!(w.training_state.templates[owner as usize][index as usize].has_extra_support("hq_field_hospital"));
    let bytes = save(&w);
    let mut loaded = w.clone();
    aoww_core::testkit::load_complete(&mut loaded, bytes).expect("actual complete Header reader");
    equal(&w, &loaded);
    let one = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let eight = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
    one.install(|| {
        aoww_core::sim::world_day::step_day(&mut w);
    });
    eight.install(|| {
        aoww_core::sim::world_day::step_day(&mut loaded);
    });
    equal(&w, &loaded);
    let bytes = save(&w);
    aoww_core::testkit::load_complete(&mut loaded, bytes).unwrap();
    one.install(|| {
        aoww_core::sim::world_day::step_day(&mut w);
    });
    eight.install(|| {
        aoww_core::sim::world_day::step_day(&mut loaded);
    });
    equal(&w, &loaded);
}
