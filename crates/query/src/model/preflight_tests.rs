use super::*;
use crate::view::state_details::{GarrisonChoice, LawChoice};
use aoww_commands::{ArmyCommand, CountryCommand, EconomyCommand};

#[test]
fn law_requires_an_available_choice_and_preserves_its_target() {
    let mut view = OccupationOptions {
        target: Some(4),
        target_tag: None,
        laws: vec![LawChoice { index: 9, name_key: String::new(), selected: false, error: Some("blocked".into()) }],
        templates: vec![],
    };
    assert!(law_command(&view, 2, 9).is_none());
    view.laws[0].error = None;
    assert!(law_command(&view, 2, 0).is_none());
    assert!(matches!(
        law_command(&view, 2, 9),
        Some(Command::Country(CountryCommand::SetOccupationLaw { owner: CountryId(2), target: Some(4), law: 9 }))
    ));
}

#[test]
fn garrison_uses_the_allowed_index_and_never_the_template_id() {
    let mut view = OccupationOptions {
        target: None,
        target_tag: None,
        laws: vec![],
        templates: vec![GarrisonChoice { index: 3, template_id: 71, name: String::new(), selected: false, error: Some("blocked".into()) }],
    };
    assert!(garrison_command(&view, 5, 3).is_none());
    view.templates[0].error = None;
    assert!(garrison_command(&view, 5, 71).is_none());
    assert!(matches!(
        garrison_command(&view, 5, 3),
        Some(Command::Army(ArmyCommand::SetGarrisonTemplate { owner: CountryId(5), template: 3 }))
    ));
}

#[test]
fn repairs_require_control_and_clear_preflight_and_use_runtime_index() {
    let mut view = StateLiveDetails {
        state: 8,
        id: 55,
        province: 41,
        state_controlled: false,
        weather: None,
        buildings: None,
        repair_error: None,
        occupation: None,
        recruitment: None,
        recruitment_error: None,
    };
    assert!(state_repair_command(&view, 1).is_none());
    view.state_controlled = true;
    view.repair_error = Some("blocked".into());
    assert!(state_repair_command(&view, 1).is_none());
    view.repair_error = None;
    assert!(matches!(
        state_repair_command(&view, 1),
        Some(Command::Economy(EconomyCommand::QueueStateRepairs { owner: CountryId(1), state: 8 }))
    ));
}
