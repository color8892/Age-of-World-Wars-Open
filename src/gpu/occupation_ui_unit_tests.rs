use super::*;

fn picker_ui() -> Ui {
    Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    )
}

fn choices() -> OccupationOptions {
    OccupationOptions {
        target: None,
        target_tag: None,
        laws: vec![
            crate::view::state_details::LawChoice { index: 3, name_key: "civilian_oversight".into(), selected: true, error: None },
            crate::view::state_details::LawChoice {
                index: 4,
                name_key: "martial_law".into(),
                selected: false,
                error: Some("This law is not currently available".into()),
            },
        ],
        templates: (0..10)
            .map(|i| crate::view::state_details::GarrisonChoice {
                index: i,
                template_id: 100 + i as u32,
                name: format!("Template {i}"),
                selected: i == 0,
                error: (i == 4).then(|| "mixed armor cannot be used as the garrison template".into()),
            })
            .collect(),
    }
}

#[test]
fn occupation_template_picker_reaches_choices_after_invalid_mixed_armor_and_pages() {
    let options = choices();
    let mut ui = picker_ui();
    let mut canvas = Image::new(1280, 800);
    let anchor = Rect { x: 1270.0, y: 790.0, w: 10.0, h: 10.0 };
    draw_picker(&mut ui, &mut canvas, anchor, Picker::Template, &options, 0);
    assert!(!ui.hits.iter().any(|h| h.name == "occupation_template_4"));
    assert!(ui.hits.iter().any(|h| h.name == "occupation_template_5"));
    assert!(ui.hits.iter().any(|h| h.name == "occupation_picker_next"));
    assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= 1280.0 && h.rect.y + h.rect.h <= 800.0));
    ui.hits.clear();
    draw_picker(&mut ui, &mut canvas, anchor, Picker::Template, &options, 999);
    assert!(ui.hits.iter().any(|h| h.name == "occupation_template_9"));
    assert!(ui.hits.iter().any(|h| h.name == "occupation_picker_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == "occupation_picker_next"));
    assert!(!ui.hits.iter().any(|h| h.name == "occupation_template_5"));
}

#[test]
fn occupation_selection_actions_carry_identity_and_keep_law_scope_separate() {
    let mut options = choices();
    assert!(matches!(
        selection_action(&options, Picker::Template, "occupation_template_5"),
        Some(crate::player::Action::TemplateGarrison { index: 5, expected_template_id: 105 })
    ));
    assert!(selection_action(&options, Picker::Template, "occupation_template_4").is_none());
    assert!(selection_action(&options, Picker::Template, "occupation_law_3").is_none());
    assert!(selection_action(&options, Picker::Default, "occupation_template_5").is_none());
    assert!(matches!(
        selection_action(&options, Picker::Default, "occupation_law_3"),
        Some(crate::player::Action::OccupationLaw { target: None, law: 3 })
    ));
    options.target = Some(7);
    options.target_tag = Some("POL".into());
    assert!(
        matches!(selection_action(&options, Picker::Country(7), "occupation_law_3"), Some(crate::player::Action::OccupationLaw { target: Some(tag), law: 3 }) if tag == "POL")
    );
    assert!(selection_action(&options, Picker::Country(8), "occupation_law_3").is_none());
    assert!(selection_action(&options, Picker::Default, "occupation_law_3").is_none());
    assert!(selection_action(&options, Picker::Country(7), "occupation_law_99").is_none());
    assert!(
        selection_action(&options, Picker::Country(7), "occupation_law_4").is_none(),
        "an unavailable law must never produce a player command"
    );
}

#[test]
fn unavailable_law_stays_visible_and_disabled() {
    let options = choices();
    let mut ui = picker_ui();
    let mut canvas = Image::new(1280, 800);
    draw_picker(&mut ui, &mut canvas, Rect { x: 40.0, y: 40.0, w: 20.0, h: 20.0 }, Picker::Default, &options, 0);
    assert!(ui.hits.iter().any(|hit| hit.name == "occupation_law_4"), "disabled row remains hoverable for its tooltip");
    assert_eq!(ui.control_states.get("occupation_law_4").map(|(_, enabled, _)| *enabled), Some(false));
    assert!(selection_action(&options, Picker::Default, "occupation_law_4").is_none());
}

#[test]
fn occupation_pending_confirmation_requires_published_queue_or_exact_choice() {
    use crate::view::state_details::{BuildingCondition, StateLiveDetails};
    let mut options = choices();
    options.templates[5].selected = true;
    assert!(pending_complete(Pending::Template { index: 5, template_id: 105 }, None, Some(&options)));
    assert!(
        !pending_complete(Pending::Template { index: 5, template_id: 106 }, None, Some(&options)),
        "an index reused for another identity does not confirm the old request"
    );
    assert!(pending_complete(Pending::Law { target: None, law: 3 }, None, Some(&options)));
    assert!(!pending_complete(Pending::Law { target: Some(7), law: 3 }, None, Some(&options)));
    let mut state = StateLiveDetails {
        state: 7,
        id: 64,
        province: 123,
        state_controlled: true,
        weather: None,
        repair_error: None,
        occupation: None,
        recruitment: None,
        recruitment_error: None,
        buildings: Some(vec![BuildingCondition {
            kind: crate::country_ai::BuildingKind::CivilFactory,
            working_thousandths: 3000,
            damaged_thousandths: 2000,
            queued_repairs: 1,
        }]),
    };
    let pending = Pending::Repairs { province: 123, queued_before: 1, damage_before: 2000 };
    assert!(!pending_complete(pending, Some(&state), None), "submission alone is not acceptance");
    state.buildings.as_mut().unwrap()[0].queued_repairs = 2;
    assert!(pending_complete(pending, Some(&state), None));
    state.buildings.as_mut().unwrap()[0].queued_repairs = 0;
    state.buildings.as_mut().unwrap()[0].damaged_thousandths = 0;
    assert!(pending_complete(pending, Some(&state), None), "completed repairs can disappear before the GUI reads the published result");
    state.state_controlled = false;
    assert!(
        !pending_complete(pending, Some(&state), None),
        "loss of control cannot be mistaken for repairs when hidden damage leaves the projection"
    );
    state.buildings = None;
    assert!(!pending_complete(pending, Some(&state), None));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn vanilla_occupation_law_buttons_have_click_targets() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    hide_unsupported(&mut ui);
    let sample = Occupation {
        default_law_name: "军事总督".into(),
        default_law_icon: 6,
        template_name: "步兵".into(),
        garrison_coverage: 1000,
        tab: Tab::Resistance,
        entries: vec![CountryEntry {
            country: 7,
            name: "示例国家".into(),
            flag: None,
            occupied: 1,
            total: 2,
            states: vec![StateRow {
                name: "示例州".into(),
                compliance: 1200,
                resistance: 600,
                resistance_target: 3500,
                garrison_coverage: 1000,
            }],
            law_name: "军事总督".into(),
            law_icon: 6,
        }],
    };
    prepare(&mut ui, Some(&sample));
    let mut canvas = Image::new(1600, 900);
    ui.draw_element(&mut canvas, windows.get(PANEL).unwrap(), Rect { x: 0.0, y: 0.0, w: 1600.0, h: 900.0 });
    draw(&mut ui, &mut canvas, &windows, &sample);
    for name in ["select_law_button", "occupation_select_7", "garrison_template_button", "resistance_tab_button", "compliance_tab_button"] {
        assert!(ui.hits.iter().any(|h| h.name == name && h.rect.w > 0.0 && h.rect.h > 0.0), "missing {name}");
    }
    assert!(!ui.hits.iter().any(|h| h.name == "select_law_button_c7s0"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn captured_states_keep_their_legal_owner_in_the_occupation_list() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let Some((mut world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let (ger, pol) = (data.tag("GER").unwrap(), data.tag("POL").unwrap());
    let state = (0..crate::testkit::state_count(&world))
        .find(|&s| {
            let capital = crate::testkit::state_capital(&world, s) as usize;
            crate::testkit::original_province_owner(&world, capital) == pol
        })
        .unwrap();
    let cap = crate::testkit::state_capital(&world, state) as usize;
    let provinces = crate::testkit::state_provinces(&world, state).to_vec();
    if let Some(&edge) = provinces.iter().find(|&&p| p as usize != cap) {
        world.controller[edge as usize] = aoww_types::CountryId(ger);
        let partial = crate::query::take_snapshot(&crate::query::RULES, &world);
        let (ui, _) = super::super::new_ui(&dir, "simp_chinese");
        let mut front = super::super::frontend::Frontend::new(&dir);
        let list = build(
            &ui,
            &crate::query::government::occupation_panel(&world, &partial, ger),
            &mut front,
            &dir,
            &HashMap::new(),
            Tab::Resistance,
        )
        .unwrap();
        assert!(!list.entries.iter().any(|e| e.country == pol), "a province alone does not transfer its state");
    }
    for &province in &provinces {
        world.controller[province as usize] = aoww_types::CountryId(ger);
    }
    world.controller[cap] = aoww_types::CountryId(ger);
    assert_eq!(crate::testkit::state_owner(&world, state), pol);
    assert_eq!(aoww_core::sim::world_map_state::state_holder(&world, state), ger);
    let snap = crate::query::take_snapshot(&crate::query::RULES, &world);
    let (ui, _) = super::super::new_ui(&dir, "simp_chinese");
    let mut front = super::super::frontend::Frontend::new(&dir);
    let occupied =
        build(&ui, &crate::query::government::occupation_panel(&world, &snap, ger), &mut front, &dir, &HashMap::new(), Tab::Resistance)
            .unwrap();
    assert!(occupied.entries.iter().any(|e| e.country == pol));
}
