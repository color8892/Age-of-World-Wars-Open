use super::*;

#[test]
fn colonial_gui_request_keeps_subject_template_identity_revision_and_exact_retry() {
    use crate::view::government::{ColonialRecruitmentChoice, ColonialRecruitmentPanel};
    let mut state = DeploymentUi {
        colonial: Some(ColonialRecruitmentPanel {
            country: 0,
            revision: 23,
            choices: vec![
                ColonialRecruitmentChoice {
                    subject: "POL".into(),
                    template: 2,
                    template_id: 900,
                    name: "Actual subject infantry".into(),
                    manpower_share: 0.75,
                    manpower: 9000,
                    days: 90,
                    blocked: None,
                },
                ColonialRecruitmentChoice {
                    subject: "FRA".into(),
                    template: 0,
                    template_id: 901,
                    name: "Other subject".into(),
                    manpower_share: 0.5,
                    manpower: 9000,
                    days: 90,
                    blocked: Some("Capacity reached".into()),
                },
            ],
        }),
        ..Default::default()
    };
    let request = colonial_click(&mut state, "colonial_recruit_0").unwrap().unwrap();
    let retry = colonial_click(&mut state, "colonial_recruit_0").unwrap().unwrap();
    assert_eq!(request.command_id, retry.command_id);
    assert_eq!(request.player_revision, 23);
    assert!(
        matches!(request.action,crate::player::Action::Recruit {template:2,expected_template_id:900,count:1,subject:Some(ref s)} if s=="POL")
    );
    assert!(colonial_click(&mut state, "colonial_recruit_1").is_err());
    colonial_click(&mut state, "colonial_subject_next").unwrap();
    assert_eq!(state.colonial_subject.as_deref(), Some("POL"));
    colonial_click(&mut state, "colonial_close").unwrap();
    assert!(state.colonial.is_none());
    // Only the open button belongs to the deployment panel; the rest are the open panel's own.
    assert!(matches!(click("colonial_open"), Some(Action::OpenColonial)));
    for inner in ["colonial_close", "colonial_subject_next", "colonial_next", "colonial_recruit_0"] {
        assert!(click(inner).is_none(), "{inner} is handled by colonial_click");
    }
}

#[test]
fn original_conveyor_priority_buttons_route_to_queue_actions() {
    assert!(matches!(click("training_priority_4_3_2"), Some(Action::SetPriority(4, 3, 2))));
    assert!(click("training_priority_4_wrong_2").is_none());
    assert!(matches!(click("training_location_4_3"), Some(Action::SetLocation(4, 3))));
    assert!(matches!(click("training_increase_4_3"), Some(Action::ResizeTrainingRun(4, 3, true))));
    assert!(matches!(click("training_decrease_4_3"), Some(Action::ResizeTrainingRun(4, 3, false))));
    assert!(click("training_increase_x_3").is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn original_conveyor_priority_buttons_have_real_hit_targets() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    hide_unsupported(&mut ui);
    let defaults = Snapshot::default();
    let snap = Snapshot {
        templates: vec![vec![DivisionTemplate::standard_infantry()]],
        training: vec![(0, 30, 90, 0.0, true, 1, u32::MAX), (0, 60, 90, 0.0, true, 1, u32::MAX)],
        ..defaults
    };
    let mut canvas = Image::new(1600, 900);
    let screen = Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 };
    prepare(&mut ui);
    ui.draw_element(&mut canvas, windows.get(PANEL).unwrap(), screen);
    draw(&mut ui, &mut canvas, &windows, &snap, 0, &UnitData::default(), &DeploymentUi::default());
    for level in 0..=2 {
        let name = format!("training_priority_0_2_{level}");
        assert!(ui.hits.iter().any(|h| h.name == name && h.rect.w > 0.0 && h.rect.h > 0.0), "missing {name}");
    }
    assert!(ui.hits.iter().any(|h| h.name == "training_location_0_2" && h.rect.w > 0.0 && h.rect.h > 0.0));
    assert!(ui.hits.iter().any(|h| h.name == "training_decrease_0_2" && h.rect.w > 0.0 && h.rect.h > 0.0));
    assert!(ui.hits.iter().any(|h| h.name == "training_increase_0_2" && h.rect.w > 0.0 && h.rect.h > 0.0));
    assert_eq!(ui.text_overrides.get("amount_conv0").map(String::as_str), Some("2"));
}
