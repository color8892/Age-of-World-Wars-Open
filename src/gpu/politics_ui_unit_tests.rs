use super::*;

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn political_advisors_have_three_live_chairs_and_a_scrolling_picker() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    // The real game data: the synthetic grid world has no characters.
    let Some((world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let ger = data.tag("GER").unwrap();
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let defaults = Snapshot::default();
    let mut snap = Snapshot {
        advisor_slots: aoww_core::sim::world_country::advisor_slots(&world, crate::sim::CountryId(ger))
            .into_iter()
            .map(|(s, h, c)| (s.to_owned(), h, c))
            .collect(),
        ..defaults
    };
    // Most of Germany's 37 political advisors hide behind focus and flag
    // gates in 1936 (as in the game); a few are open.
    let pa = snap.advisor_slots.iter().find(|(s, _, _)| s == "political_advisor").unwrap();
    assert!(pa.2.len() >= 2, "Germany has open political advisors, got {}: {:?}", pa.2.len(), pa.2);
    // The picker's scrolling is exercised with the real candidates repeated
    // to a length no 1936 country reaches.
    let real = snap.advisor_slots.iter().find(|(s, _, _)| s == "political_advisor").unwrap().2.clone();
    let mut long = real.clone();
    while long.len() < 12 {
        long.extend_from_slice(&real);
    }
    for (s, _, c) in snap.advisor_slots.iter_mut() {
        if s == "political_advisor" {
            *c = long.clone();
        }
    }
    let leader = CountryInfo::default();
    let p = Politics {
        snap: &snap,
        panel: &crate::query::government::politics_from_snapshot(&snap, ger, &world.st.idea_data, &world.people.character_data),
        player: ger,
        tag: "GER",
        leader: &leader,
        focus: None,
        ideas: &world.st.idea_data,
        colors: [[0; 3]; 4],
        subjects: &[],
        exiles: &[],
    };
    let mut canvas = Image::new(1600, 900);
    let state = PoliticsUi::default();
    draw(&mut ui, &mut canvas, &windows, &p, &state);
    for seat in 0..3 {
        assert!(ui.hits.iter().any(|h| h.name == format!("political_advisor_open_{seat}")), "seat {seat} has a click target");
    }
    let mut ui = super::super::new_ui(&dir, "simp_chinese").0;
    let defaults = PoliticsUi::default();
    let state = PoliticsUi { advisor_picker: Some(0), advisor_scroll: 3, ..defaults };
    draw(&mut ui, &mut canvas, &windows, &p, &state);
    let hit = ui.hits.iter().find(|h| h.name.starts_with("political_advisor_pick_")).expect("a scrolled candidate is clickable");
    assert!(hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.y + hit.rect.h <= 900.0);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn subject_manager_uses_vanilla_history_rows_and_opens_diplomacy_target() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let Some((world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let Some(player) = data.tag("ENG") else { return };
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let mut front = super::super::frontend::Frontend::new(&dir);
    let subjects = subject_rows(&crate::query::government::subjects(&world, player), &mut front, &dir, &ui.loc);
    assert!(subjects.iter().any(|row| row.tag == "CAN"), "British Canada should appear in the historical subject list");
    let row = subjects.iter().find(|row| row.tag == "CAN").unwrap();
    let country = row.country;
    let snap = Snapshot::default();
    let leader = CountryInfo::default();
    let p = Politics {
        snap: &snap,
        panel: &crate::query::government::politics_from_snapshot(&snap, player, &world.st.idea_data, &world.people.character_data),
        player,
        tag: "ENG",
        leader: &leader,
        focus: None,
        ideas: &world.st.idea_data,
        colors: [[0; 3]; 4],
        subjects: &subjects,
        exiles: &[],
    };
    let state = PoliticsUi { subjects_open: true, ..Default::default() };
    let mut canvas = Image::new(1600, 900);
    draw(&mut ui, &mut canvas, &windows, &p, &state);
    assert!(ui.hits.iter().any(|hit| hit.name == "show_subjects_button"));
    assert!(ui.hits.iter().any(|hit| hit.name == format!("subject_select_{country}")), "subject rows are clickable");
    assert!(ui.hits.iter().any(|hit| hit.name == format!("subject_autonomy_down_{country}")), "the previous-tier arrow is a real button");
    assert!(ui.hits.iter().any(|hit| hit.name == format!("subject_autonomy_up_{country}")), "the next-tier arrow is a real button");
    assert!(ui.hits.iter().any(|hit| hit.name == "subjects_grid"), "the modal blocks click-through and captures list scrolling");
    assert_eq!(
        ui.text_overrides.get("autonomy_country_name_CAN"),
        Some(&super::super::labels::country_name(&ui.loc, crate::query::presentation::country_appearance(&world, country).as_ref()))
    );
    assert!(ui.frame_overrides.contains_key(&format!("subject_progress_{country}")), "the row visualizes its freedom level");
    assert!(matches!(click("show_subjects_button", &state), Some(Action::ToggleSubjects)));
    assert!(matches!(click(&format!("subject_select_{country}"), &state), Some(Action::ShowSubject(c)) if c == country));
    assert!(
        matches!(click(&format!("subject_autonomy_down_{country}"), &state), Some(Action::ChangeSubjectAutonomy { country: c, increase: false }) if c == country)
    );
    assert!(
        matches!(click(&format!("subject_autonomy_up_{country}"), &state), Some(Action::ChangeSubjectAutonomy { country: c, increase: true }) if c == country)
    );
    assert!(matches!(click("subjects_grid", &state), Some(Action::SubjectsBackground)));
    assert!(matches!(click("close_button", &state), Some(Action::ToggleSubjects)));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn exile_manager_draws_hosted_governments_with_a_reinstate_button() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let Some((world, data)) = crate::testkit::real_world(crate::sim::WarMode::None) else { return };
    let (player, fra) = (data.tag("ENG").unwrap(), data.tag("FRA").unwrap());
    let (mut ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let row = |country: u16, tag: &str, can_reinstate: bool| ExileRow {
        country,
        tag: tag.into(),
        name: tag.into(),
        legitimacy: 42.0,
        manpower: 12_000,
        capitulated: !can_reinstate,
        liberated: false,
        can_reinstate,
        hosted_by_viewer: true,
        can_equip: true,
        divisions_unlocked: true,
        air_unlocked: false,
        leaders_unlocked: vec![true, false, false],
        flag: None,
        occupier_flags: Vec::new(),
        air_recruitment: Vec::new(),
    };
    let exiles = [row(fra, "FRA", true), row(data.tag("POL").unwrap(), "POL", false)];
    let snap = Snapshot::default();
    let leader = CountryInfo::default();
    let p = Politics {
        snap: &snap,
        panel: &crate::query::government::politics_from_snapshot(&snap, player, &world.st.idea_data, &world.people.character_data),
        player,
        tag: "ENG",
        leader: &leader,
        focus: None,
        ideas: &world.st.idea_data,
        colors: [[0; 3]; 4],
        subjects: &[],
        exiles: &exiles,
    };
    let state = PoliticsUi { exiles_open: true, ..Default::default() };
    let mut canvas = Image::new(1600, 900);
    draw(&mut ui, &mut canvas, &windows, &p, &state);
    assert!(ui.hits.iter().any(|hit| hit.name == "show_exiles_collaborations_button"));
    assert!(ui.hits.iter().any(|hit| hit.name == format!("exile_reinstate_{fra}")), "each row has its Reinstate button");
    let pol = data.tag("POL").unwrap();
    assert!(ui.hits.iter().any(|hit| hit.name == format!("exile_equip_{pol}")), "a capitulated exile's button sends equipment");
    assert!(matches!(click(&format!("exile_equip_{pol}"), &state), Some(Action::EquipExile(c)) if c == pol));
    assert!(ui.hits.iter().any(|hit| hit.name == "exiles_grid"), "the modal blocks click-through and captures list scrolling");
    assert_eq!(ui.text_overrides.get("legitimacy_FRA").map(String::as_str), Some("42"));
    assert_eq!(ui.text_overrides.get("manpower_text_FRA").map(String::as_str), Some("12000"));
    assert_eq!(ui.frame_overrides.get("exile_legitimacy_progress_FRA"), Some(&42));
    // Reward icons: reached ones in colour (frames 1-3), the others greyed (4-6).
    assert_eq!(ui.frame_overrides.get("exile_division_recruitment_FRA"), Some(&1));
    assert_eq!(ui.frame_overrides.get("exile_airwing_recruitment_FRA"), Some(&6));
    assert_eq!(ui.frame_overrides.get("exile_army_leader_recruitment_1_FRA"), Some(&2));
    assert_eq!(ui.frame_overrides.get("exile_army_leader_recruitment_2_FRA"), Some(&5));
    assert!(!UNSUPPORTED.contains(&"show_exiles_collaborations_button"));
    assert!(matches!(click("show_exiles_collaborations_button", &PoliticsUi::default()), Some(Action::ToggleExiles)));
    assert!(matches!(click("close_button", &state), Some(Action::ToggleExiles)));
    assert!(matches!(click("exiles_grid", &state), Some(Action::ExilesBackground)));
    assert!(matches!(click(&format!("exile_reinstate_{fra}"), &state), Some(Action::ReinstateExile(c)) if c == fra));
}

#[test]
fn country_population_formats_units_and_renders_from_snapshot() {
    assert_eq!(format_country_population(true, 1_500_000), "Population: 1.50M");
    assert_eq!(format_country_population(true, 1_000_000), "Population: 1.00M");
    assert_eq!(format_country_population(true, 25_400), "Population: 25.4K");
    assert_eq!(format_country_population(true, 1_000), "Population: 1.0K");
    assert_eq!(format_country_population(true, 999), "Population: 999");
    assert_eq!(format_country_population(true, 0), "Population: 0");
    assert_eq!(format_country_population(false, 1_500_000), "人口: 1.50M");
    assert_eq!(format_country_population(false, 25_400), "人口: 25.4K");
    assert_eq!(format_country_population(false, 42), "人口: 42");

    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "aoww-politics-pop-font-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(root.join("font")).unwrap();
    let mut atlas = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 4, 0, 32, 40];
    atlas.extend([255u8; 64]);
    std::fs::write(root.join("font/atlas.tga"), atlas).unwrap();
    let mut font = String::from("common lineHeight=16 base=12\npage id=0 file=\"atlas.tga\"\n");
    let glyphs = (32u32..=126).chain("人口".chars().map(u32::from)).collect::<std::collections::BTreeSet<_>>();
    for id in glyphs {
        font.push_str(&format!("char id={id} x=0 y=0 width=1 height=1 xoffset=0 yoffset=0 xadvance=5 page=0\n"));
    }
    std::fs::write(root.join("font/card.fnt"), font).unwrap();

    let mut gfx = crate::assets::gfx::GfxDb::default();
    gfx.fonts
        .insert("hoi_16mbs".into(), crate::assets::gfx::FontDef { files: vec!["font/card".into()], color: [255; 4], ..Default::default() });
    let mut ui = Ui::new(&root, gfx, crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() });
    ui.set_own_root(true);

    let snap = Snapshot { country_population: vec![0, 42_500_000], ..Snapshot::default() };
    let panel = crate::view::government::PoliticsView::default();
    let leader = CountryInfo::default();
    let ideas = crate::ideas_data::IdeaData::default();
    let p = Politics {
        snap: &snap,
        panel: &panel,
        player: 1,
        tag: "TST",
        leader: &leader,
        focus: None,
        ideas: &ideas,
        colors: [[0; 3]; 4],
        subjects: &[],
        exiles: &[],
    };
    let windows = HashMap::new();
    let state = PoliticsUi::default();
    let mut canvas = Image::new(1600, 900);

    draw(&mut ui, &mut canvas, &windows, &p, &state);
    assert!(ui.labels.iter().any(|(text, _)| text == "Population: 42.50M"), "expected English population label");

    ui.labels.clear();
    ui.hits.clear();
    ui.loc.language = "l_simp_chinese".into();
    draw(&mut ui, &mut canvas, &windows, &p, &state);
    assert!(ui.labels.iter().any(|(text, _)| text == "人口: 42.50M"), "expected Chinese population label");

    std::fs::remove_file(root.join("font/card.fnt")).unwrap();
    std::fs::remove_file(root.join("font/atlas.tga")).unwrap();
    std::fs::remove_dir(root.join("font")).unwrap();
    std::fs::remove_dir(root).unwrap();
}
