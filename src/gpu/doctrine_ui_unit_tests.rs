use super::*;
use crate::sim::CountryId;

#[test]
fn tabs_the_prompt_and_the_list_become_actions() {
    assert!(matches!(click("doctrine_folder_2"), Some(Action::Folder(2))));
    assert!(matches!(click("grand_doctrine_button"), Some(Action::TogglePicker)));
    assert!(matches!(click("choose_grand_doctrine_land_mobile_warfare"), Some(Action::Choose(id)) if id == "land_mobile_warfare"));
    assert!(click("close_button").is_none(), "the view's own close stays with the panel");
    assert!(
        matches!(click("doctrine_bank_use_123::land_track"),Some(Action::UseBank {track,amount}) if track=="land_track" && amount==0.123)
    );
    assert!(matches!(click("doctrine_bank_next"), Some(Action::BankPage(1))));
    assert!(click("doctrine_bank_use_0::land_track").is_none());
    assert!(click("doctrine_bank_use_99999999999::land_track").is_none());
    assert!(click("doctrine_bank_use_123::").is_none());
    assert!(
        matches!(click("doctrine_sub_choose_infantry::alpha"),Some(Action::ChooseSub {track,doctrine}) if track=="infantry" && doctrine=="alpha")
    );
    assert!(matches!(click("doctrine_sub_next"), Some(Action::SubPage(1))));
    assert!(click("doctrine_sub_choose_::alpha").is_none());
}
#[test]
fn player_ui_doctrine_bank_pages_only_offer_live_withdrawals() {
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let banks = (0..8)
        .map(|i| crate::view::presentation::DoctrineBankView {
            track: format!("track_{i}"),
            reserve_milli: 250,
            withdrawable_milli: if i == 0 { 0 } else { 123 },
        })
        .collect();
    let mut d = Doctrine {
        folders: Vec::new(),
        folder: 0,
        picker: false,
        choices: Vec::new(),
        banks,
        bank_page: 0,
        sub_choices: Vec::new(),
        sub_page: 0,
    };
    let mut image = Image::new(1280, 800);
    draw_banks(&mut ui, &mut image, &d);
    assert!(!ui.hits.iter().any(|h| h.name.ends_with("::track_0")));
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_bank_use_123::track_5"));
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_bank_next"));
    ui.clear_controls();
    d.bank_page = 1;
    draw_banks(&mut ui, &mut image, &d);
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_bank_use_123::track_7"));
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_bank_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == "doctrine_bank_next"));
    assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= 1280.0 && h.rect.y + h.rect.h <= 800.0));
}
#[test]
fn player_ui_subdoctrine_choices_share_payment_gate_and_reach_later_pages() {
    use crate::doctrines::{DoctrineNode, DoctrineReward};
    use crate::sim::{Command, WarMode};
    use std::sync::Arc;
    let data = crate::testkit::grid_data(12, 3, &["GER", "FRA"], 1, 1);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(12, 3, 0)), &data, WarMode::None, 1.0);
    let st = Arc::make_mut(&mut w.st);
    let doctrines = Arc::make_mut(&mut st.doctrine_data);
    doctrines.nodes.insert(
        "grand".into(),
        DoctrineNode {
            id: "grand".into(),
            folder: "land".into(),
            name_key: "grand".into(),
            tracks: vec!["infantry".into()],
            ..Default::default()
        },
    );
    doctrines.nodes.insert(
        "sf_grand".into(),
        DoctrineNode {
            id: "sf_grand".into(),
            folder: "special_forces".into(),
            name_key: "sf_grand".into(),
            tracks: vec!["commando".into()],
            ..Default::default()
        },
    );
    doctrines.nodes.insert(
        "sf_sub".into(),
        DoctrineNode {
            id: "sf_sub".into(),
            name_key: "sf_sub".into(),
            track: "commando".into(),
            xp_type: "army".into(),
            xp_cost: 10,
            ..Default::default()
        },
    );
    for i in 0..8 {
        let id = format!("sub_{i}");
        doctrines.nodes.insert(
            id.clone(),
            DoctrineNode {
                id: id.clone(),
                name_key: id,
                track: "infantry".into(),
                xp_type: "army".into(),
                xp_cost: 10,
                rewards: vec![DoctrineReward { mastery: 1000, ..Default::default() }],
                ..Default::default()
            },
        );
    }
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "grand".into() })],
    );
    w.experience.army_experience[0] = 999;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(0), doctrine: "sf_grand".into() })],
    );
    assert_eq!(FOLDERS.len(), 4);
    let special = crate::query::presentation::doctrine_panel(&crate::query::RULES, &w, 0, 3);
    assert_eq!(special.sub_choices.len(), 1);
    assert_eq!(special.sub_choices[0].doctrine, "sf_sub");
    let before = crate::testkit::world_bytes(&w);
    let q = crate::query::presentation::doctrine_panel(&crate::query::RULES, &w, 0, 0);
    assert_eq!(q.sub_choices.len(), 8);
    assert!(q.sub_choices.iter().all(|s| !s.selectable));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    w.experience.army_experience[0] = 1000;
    let q = crate::query::presentation::doctrine_panel(&crate::query::RULES, &w, 0, 0);
    assert!(q.sub_choices.iter().all(|s| s.selectable));
    let mut ui = Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut d = build(&ui, &q, false);
    d.sub_page = 1;
    let mut image = Image::new(1280, 800);
    draw_subs(&mut ui, &mut image, &d);
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_sub_choose_infantry::sub_7"));
    assert!(ui.hits.iter().any(|h| h.name == "doctrine_sub_prev"));
    assert!(!ui.hits.iter().any(|h| h.name == "doctrine_sub_next"));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Country(crate::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(0),
            track: "infantry".into(),
            doctrine: "sub_7".into(),
        })],
    );
    assert_eq!(w.experience.army_experience[0], 0);
    assert_eq!(w.research.doctrines.doctrine_progress[0][0].sub, "sub_7");
    w.experience.army_experience[0] = 1000;
    let q = crate::query::presentation::doctrine_panel(&crate::query::RULES, &w, 0, 0);
    let chosen = q.sub_choices.iter().find(|s| s.doctrine == "sub_7").unwrap();
    assert!(chosen.chosen && !chosen.selectable);
    aoww_core::sim::doctrine_progress::add_doctrine_mastery(&mut w, CountryId(0), "infantry", 1.0);
    let q = crate::query::presentation::doctrine_panel(&crate::query::RULES, &w, 0, 0);
    assert!(q.sub_choices.iter().find(|s| s.doctrine == "sub_7").unwrap().completed);
    assert!(aoww_core::sim::doctrine_progress::sub_doctrine_check(&w, CountryId(0), "unknown", "sub_0", true).is_err());
    assert!(aoww_core::sim::doctrine_progress::sub_doctrine_check(&w, CountryId(u16::MAX), "infantry", "sub_0", true).is_err());
}
