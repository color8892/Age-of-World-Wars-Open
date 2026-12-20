use super::*;

/// Our own `ui/` directory: fonts load as plain files (no game install) and
/// cover both traditional and simplified text through the SC fallback.
#[cfg(feature = "gui")]
#[test]
fn own_ui_root_loads_every_contract_font_with_both_scripts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("ui");
    let gfx = crate::assets::gfx::load(&root);
    let mut ui = Ui::new(&root, gfx, Loc { language: "l_english".into(), entries: Default::default() });
    ui.set_own_root(true);
    assert!(ui.own_root());
    for name in ["hoi_14mbs", "hoi_16mbs", "hoi_18", "hoi_18mbs", "hoi_20b", "hoi_24header", "hoi_36header"] {
        let font = ui.font(name).unwrap_or_else(|| panic!("{name}: {:?}", ui.missing));
        for ch in ['A', '戰', '战'] {
            assert!(font.glyphs.contains_key(&(ch as u32)), "{name} lacks {ch}");
        }
        assert!(font.measure("戰爭 战争 War") > 0);
    }
    assert!(ui.missing.is_empty(), "{:?}", ui.missing);
}

/// Every window the game code opens exists in our own UI, with the children it cannot go without.
#[cfg(feature = "gui")]
#[test]
fn own_ui_defines_every_window_the_game_opens() {
    use crate::assets::gui::Element;
    fn has(e: &Element, name: &str) -> bool {
        e.name == name || e.children.iter().any(|c| has(c, name))
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("ui");
    let windows = crate::assets::gui::load_all(&root);
    let contract: &[(&str, &[&str])] = &[
        ("countrydecisionview", &["decision_grid", "close_button"]),
        ("category_header", &["icon", "name_text"]),
        ("category_end", &[]),
        ("decision_item", &["btn_bg", "icon", "name_text", "cost_and_timer_text", "btn_select"]),
        ("countrydiplomacyview", &["countries_grid", "country_info", "country_list", "actions_grid", "chart", "progress"]),
        ("diplomacy_action_entry", &["diplo_actions_entry_bg", "name", "cost"]),
        ("diplomacy_country_list_country_entry", &["diplolist_country_flag", "name", "relations"]),
        ("waroverview_window", &["attacker_grid", "defender_grid", "header_desc", "close_button"]),
        ("war_ally_entry", &["country_flag", "country_name", "divisions", "ic"]),
        ("mainmenu_panel_bottom", &["single_player_button", "settings_button", "credits_button", "nudge_button", "exit_button"]),
        (
            "ingamemenu",
            &[
                "menu_load_button",
                "menu_save_button",
                "menu_gamesettings_button",
                "menu_playthrough_stats_button",
                "menu_resign_button",
                "menu_quit_button",
                "menu_close_button",
            ],
        ),
        ("manage_subjects_window", &["subjects_grid"]),
        ("subject_item", &["autonomy_country_flag", "prev_autonomy_level", "next_autonomy_level"]),
        ("exiles_window", &["exiles_grid"]),
        ("exile_item", &["exile_country_flag", "reinstate_btn"]),
        ("countryproductionlineview", &["item_grid", "infantry_button", "show_equipment"]),
        ("production_military_line_entry", &["equipment_icon", "factories_grid", "close_production_line"]),
        ("production_military_factory_item", &[]),
        ("production_equipment_window_military", &["equipments"]),
        ("countryconstructionsview", &["item_grid", "shared_item_grid"]),
        ("start_construction_entry", &["start_construction_button", "start_construction_overlay"]),
        ("production_building_line_entry", &["picture", "progress", "increase_priority", "decrease_priority", "close_production_line"]),
        ("countrytechnologyview", &["research_slots_grid", "facilities", "research_slots_tab", "facilities_tab"]),
        ("research_slot_entry", &["technology", "research_progressbar", "title"]),
        ("countrytechtreeview", &["infantry_folder", "infantry_folder_tab", "industry_folder", "industry_folder_tab"]),
        ("techtree_infantry_folder_item", &["Icon", "Name"]),
        ("techtree_infantry_folder_small_item", &["Icon", "bg"]),
        ("techtree_industry_folder_item", &["Icon", "Name"]),
        ("techtree_industry_folder_small_item", &["Icon", "bg"]),
        ("countrylogisticsview", &["materiel_grid", "viewing_flag", "general_info", "expand_button"]),
        ("logistics_overview_land_equipment_entry", &["equipment_icon", "status_progressbar"]),
        ("countrytradeview", &["resources", "filters", "trade_grid", "sort_country"]),
        ("resources_info_entry", &["resources_icon"]),
        ("resources_filter_entry", &["background", "icon"]),
        ("country_trade_entry", &["country_flag"]),
        ("countryfactionview", &["faction_name", "countries_grid"]),
        ("faction_influence_item", &["flag", "ratio"]),
        ("countryoccupationview", &["occupation_territories_list", "resistance_tab_button", "compliance_tab_button"]),
        ("occupied_territory_country_entry", &["flag", "select_law_button"]),
        ("occupied_territory_state_entry", &["state_name"]),
        ("world_tension_popup", &["tension_entries_wnd", "sort_date_button", "show_wars_button"]),
        ("world_tension_entry", &["country_flag", "reason"]),
        ("countrydeploymentview", &["deployments_list_gridbox"]),
        ("templatedeploymentwindow", &["templates_grid"]),
        ("military_deployment_conveyor_view", &["deploy_location_button", "cancel_conveyor_button"]),
        ("military_deployment_line_view", &["cancel_line_button"]),
        ("named_division_template_entry", &["add_template_button", "edit_button"]),
        ("countrystateview", &["state_info_window", "state_building_entries", "state_owners", "controller_flag"]),
        ("state_building_entry", &["building_picture", "level"]),
        ("political_ideas_window", &["title", "grid"]),
        ("political_selectable_idea_entry_list", &["idea_entry_bg", "icon", "name", "traits_container"]),
        ("country_doctrine_view", &["folders_grid", "grand_doctrine", "no_grand_doctrine_info"]),
        ("doctrine_folder_tab", &["folder_button", "folder_name"]),
        ("doctrine_list_item", &["select_button", "selected_frame", "doctrine_icon"]),
        (
            "countryofficercorpview",
            &["army_chief_advisors", "navy_chief_advisors", "air_chief_advisors", "high_command_advisors", "theorist_advisors"],
        ),
        ("army_chief_entry", &["button", "leader_text"]),
        ("navy_chief_entry", &["button"]),
        ("air_chief_entry", &["button"]),
        ("high_command_entry", &["button"]),
        ("country_view_advisor_entry", &["button"]),
        ("naviesview_window", &["detailed_fleet_box"]),
        ("fleet_view_header", &["fleet_name", "insigna"]),
        ("air_groups_view", &["air_group_view_entries"]),
        ("air_group_view_entry", &["select_btn", "unit_name"]),
        ("wing_entry_compact", &["wing_button", "planes_count"]),
        ("EventWindow", &["Title", "midsection", "Description", "bottom_Window", "options_grid", "event_picture"]),
        ("EventWindow_News", &["Title", "midsection", "Description", "bottom_Window", "options_grid", "event_picture"]),
        ("event_option_entry", &["Name"]),
        ("countryarmyview", &["close_button"]),
        ("countrydivisiondesignerview", &["division_title", "close_button", "save_button", "reset_button", "duplicate_button"]),
        ("tutorial_screen_1", &["name", "tut_1_text_1", "close_button"]),
        ("find_view", &["to_find_text", "results_grid_box"]),
        ("find_view_item", &["name"]),
        ("right_click_entry", &["button"]),
        ("global_alerticon_window", &["icon", "red_alert_glow", "yellow_alert_glow"]),
    ];
    for (window, children) in contract {
        let found = windows.get(*window).unwrap_or_else(|| panic!("no window {window}"));
        for child in *children {
            assert!(has(found, child), "{window} lacks {child}");
        }
    }
}

/// Own layouts use only sprites and fonts our own `.gfx` defines, and the
/// pause menu keeps every button the game code wires by name.
#[cfg(feature = "gui")]
#[test]
fn own_layouts_use_only_own_sprites_and_fonts_and_keep_the_wired_buttons() {
    use crate::assets::gui::Element;
    fn walk<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
        out.push(e);
        for child in &e.children {
            walk(child, out);
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("ui");
    let gfx = crate::assets::gfx::load(&root);
    let windows = crate::assets::gui::load_all(&root);
    let mut all = Vec::new();
    #[expect(clippy::iter_over_hash_type, reason = "collects every element; the checks below do not depend on order")]
    for window in windows.values() {
        walk(window, &mut all);
    }
    // Pictures of game content, not of the interface: they come from the data pack (see
    // `Ui::set_content_root`) and are replaced with it. Keep this list short and content only.
    const CONTENT_SPRITES: &[&str] = &["GFX_buildings_strip", "GFX_resources_strip", "GFX_technology_medium"];
    for e in &all {
        for sprite in [&e.sprite, &e.background].into_iter().flatten() {
            assert!(
                gfx.sprites.contains_key(sprite.as_str()) || CONTENT_SPRITES.contains(&sprite.as_str()),
                "{} uses undefined sprite {sprite}",
                e.name
            );
        }
        if let Some(font) = &e.font {
            assert!(gfx.fonts.contains_key(font.as_str()), "{} uses undefined font {font}", e.name);
        }
    }
    // Names src/gpu/frontend.rs and app_session.rs look up in each front-end window.
    for (window, wired) in [
        ("mainmenu_panel_bottom", &["single_player_button", "settings_button", "exit_button"][..]),
        ("gamesetup_scenario_window", &["bookmarks", "bookmark_title", "bookmark_desc", "back_button", "select_button"]),
        ("bookmark_entry", &["bookmark_entry", "icon", "date"]),
        (
            "gamesetup_interesting_countries_window",
            &[
                "leader",
                "ideology",
                "government",
                "elections",
                "party",
                "history",
                "nation_title",
                "minor_country_leader",
                "countries",
                "countries_medium",
                "ideas",
                "focus",
                "back_button",
                "select_button",
            ],
        ),
        ("country_entry", &["country", "country_flag", "country_name", "country_leader"]),
        ("country_entry_medium", &["country", "country_flag"]),
        ("spirit_idea_entry", &["icon"]),
        ("focus_entry", &["icon"]),
    ] {
        let mut present = Vec::new();
        walk(&windows[window], &mut present);
        for name in wired {
            assert!(present.iter().any(|e| e.name == *name), "{window} lacks {name}");
        }
    }
    assert!(windows.contains_key("frontend_background"));
    let mut menu = Vec::new();
    walk(&windows["ingamemenu"], &mut menu);
    for wired in
        ["menu_load_button", "menu_save_button", "menu_gamesettings_button", "menu_resign_button", "menu_quit_button", "menu_close_button"]
    {
        assert!(menu.iter().any(|e| e.name == wired), "ingamemenu lacks {wired}");
    }
}
#[test]
fn dynamic_image_override_keeps_dimensions_and_empty_sprites_stay_empty() {
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "english".into(), entries: Default::default() });
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\n";
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("missing"), "", metadata).unwrap())));
    let mut image = Image::new(4, 2);
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        pixel.copy_from_slice(&[10, 20, 30, 255]);
    }
    ui.image_overrides.insert("flag".into(), Rc::new(image));
    let element = Element { name: "flag".into(), sprite: Some("GFX_runtime_flag".into()), scale: 1.0, ..Default::default() };
    let mut canvas = Image::new(12, 12);
    ui.draw_element(&mut canvas, &element, Rect { x: 0.0, y: 0.0, w: 12.0, h: 12.0 });
    assert_eq!(canvas.pixel(3, 1), [10, 20, 30, 255]);
    assert_eq!(canvas.pixel(4, 1), [0; 4]);
    assert_eq!(canvas.pixel(3, 2), [0; 4]);
    assert!(!ui.has_sprite(""));
    ui.draw_sprite(&mut canvas, "", 1, Rect { x: 0.0, y: 0.0, w: 12.0, h: 12.0 });
    assert!(ui.resolve_sprite("").is_none() && ui.texture("").is_none());
    assert!(!ui.art_stats().unwrap().unknown_dimensions.contains(""));
}
#[test]
fn placeholder_size_and_direct_image_use_shared_resolver() {
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_test\t24\t8\t3\tcornered\t3\t3\ttrue\nimage:gfx/picture.tga\t10\t12\t1\tplain\t0\t0\tfalse\n";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("missing"), "", metadata).unwrap())));
    let handle = ui.art_handle().unwrap();
    assert!(ui.has_sprite("GFX_test"));
    assert_eq!(ui.sprite_size("GFX_test"), Some((8.0, 8.0)));
    let picture = ui.texture("gfx\\picture.tga").unwrap();
    assert_eq!((picture.width, picture.height), (10, 12));
    let mut canvas = Image::new(8, 8);
    ui.draw_sprite(&mut canvas, "GFX_test", 3, Rect { x: 2.0, y: 2.0, w: 2.0, h: 2.0 });
    assert!(canvas.rgba.iter().any(|&b| b != 0));
    for y in 0..8 {
        for x in 0..8 {
            if !(2..4).contains(&x) || !(2..4).contains(&y) {
                assert_eq!(canvas.pixel(x, y), [0; 4], "small nine-slice escaped its target at {x},{y}");
            }
        }
    }
    assert!(Rc::ptr_eq(&handle, &ui.art_handle().unwrap()));
    assert!(ui.art_stats().unwrap().unknown_dimensions.is_empty());
    ui.texture("unknown.tga");
    assert!(ui.art_stats().unwrap().unknown_dimensions.contains("image:unknown.tga"));
}
#[test]
fn sprite_override_selects_and_clamps_frame_and_preserves_logical_size() {
    use crate::assets::gfx::{Sprite, SpriteKind};
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.gfx.sprites.insert("GFX_strip".into(), Sprite { texture: "synthetic".into(), frames: 3, kind: SpriteKind::Plain });
    let mut strip = Image::new(6, 1);
    strip.rgba.copy_from_slice(&[10, 0, 0, 255, 10, 0, 0, 255, 20, 0, 0, 255, 20, 0, 0, 255, 30, 0, 0, 255, 30, 0, 0, 255]);
    ui.textures.insert("synthetic".into(), Some(Rc::new(strip)));
    assert!(ui.set_sprite_image_override("goal", "GFX_strip", 99));
    assert_eq!(ui.image_overrides["goal"].pixel(0, 0), [30, 0, 0, 255]);
    assert_eq!(ui.image_override_sizes["goal"], (2.0, 1.0));
    assert!(ui.set_sprite_image_override("goal", "GFX_strip", 0));
    assert_eq!(ui.image_overrides["goal"].pixel(0, 0), [10, 0, 0, 255]);
    assert!(!ui.set_sprite_image_override("goal", "missing", 1));
    assert!(!ui.image_overrides.contains_key("goal"));
    assert!(!ui.image_override_sizes.contains_key("goal"));

    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nlarge\t1200\t600\t2\tplain\t0\t0\tfalse\n";
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap())));
    assert!(ui.set_sprite_image_override("goal", "large", 2));
    assert_eq!(ui.image_override_sizes["goal"], (600.0, 600.0));
    assert!(ui.image_overrides["goal"].width < 600);
    ui.clear_image_override("goal");
    assert!(!ui.image_overrides.contains_key("goal") && !ui.image_override_sizes.contains_key("goal"));
}

#[test]
fn subpixel_nine_slice_tiled_centre_remains_visible() {
    let metadata =
        "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nwide\t8192\t8192\t1\tcornered\t4095\t4095\ttrue\n";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap())));
    let mut canvas = Image::new(10, 10);
    ui.draw_sprite(&mut canvas, "wide", 1, Rect { x: -4091.0, y: -4091.0, w: 8194.0, h: 8194.0 });
    assert!(canvas.pixel(5, 5)[3] > 0);
}

#[test]
fn fractional_native_strip_preserves_layout_and_last_frame() {
    let dir = std::env::temp_dir().join(format!("aoww-art-fractional-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Two 1px frames: opaque red then opaque blue, BGRA top-down TGA.
    let mut bytes = vec![0u8; 18];
    bytes[2] = 2;
    bytes[12] = 2;
    bytes[14] = 1;
    bytes[16] = 32;
    bytes[17] = 0x28;
    bytes.extend_from_slice(&[0, 0, 255, 255, 255, 0, 0, 255]);
    std::fs::write(dir.join("strip.tga"), bytes).unwrap();
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_fractional\t71\t32\t2\tplain\t0\t0\tfalse\n";
    let pack = "icon = { id = GFX_fractional file = strip.tga frames = 2 }";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Pack, &dir, pack, metadata).unwrap())));
    assert_eq!(ui.sprite_size("GFX_fractional"), Some((35.5, 32.0)));
    assert!(ui.set_sprite_image_override("goal", "GFX_fractional", 1));
    assert_eq!(ui.image_overrides["goal"].pixel(0, 0), [255, 0, 0, 255]);
    assert!(ui.set_sprite_image_override("goal", "GFX_fractional", 2));
    assert_eq!(ui.image_override_sizes["goal"], (35.5, 32.0));
    assert_eq!(ui.image_overrides["goal"].pixel(0, 0), [0, 0, 255, 255]);
    assert!(!ui.art_stats().unwrap().unknown_dimensions.contains("GFX_fractional"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn oversized_corner_border_keeps_native_size_and_is_reported() {
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_sort\t60\t23\t1\tcornered\t20\t12\ttrue\n";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap())));
    assert_eq!(ui.sprite_size("GFX_sort"), Some((60.0, 23.0)));
    assert!(ui.art_stats().unwrap().invalid_borders.contains("GFX_sort"));
    assert!(!ui.art_stats().unwrap().unknown_dimensions.contains("GFX_sort"));
    let mut canvas = Image::new(60, 23);
    ui.draw_sprite(&mut canvas, "GFX_sort", 1, Rect { x: 0.0, y: 0.0, w: 60.0, h: 23.0 });
    assert!(canvas.rgba.iter().any(|&pixel| pixel != 0));
}

#[test]
fn fallback_surfaces_follow_gui_intent_runtime_captions_and_keep_icon_role() {
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    let meta = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC\t240\t40\t2\tplain\t0\t0\tfalse\n";
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", meta).unwrap())));
    let r = Rect { x: 0.0, y: 0.0, w: 120.0, h: 40.0 };
    let mut button = Element {
        kind: "buttontype".into(),
        name: "captioned".into(),
        sprite: Some("GFX_ABC".into()),
        font: Some("missing-font".into()),
        size: (Len::Px(120.0), Len::Px(40.0)),
        frame: 1,
        scale: 1.0,
        ..Default::default()
    };
    ui.text_overrides.insert("captioned".into(), "Runtime caption".into());
    ui.hovered = Some("captioned".into());
    let mut canvas = Image::new(120, 40);
    ui.draw_element(&mut canvas, &button, r);
    assert!(!canvas.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    assert!(ui.hits.iter().any(|h| h.name == "captioned" && h.rect.w == 120.0));
    button.kind = "icontype".into();
    button.name = "Header_BG".into();
    button.font = None;
    let mut background = Image::new(120, 40);
    ui.draw_element(&mut background, &button, r);
    assert!(!background.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    button.name = "real_icon".into();
    let mut icon = Image::new(120, 40);
    ui.draw_element(&mut icon, &button, r);
    assert!(icon.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    let mut direct = Image::new(120, 40);
    ui.draw_surface_sprite(&mut direct, "GFX_ABC", 2, r);
    assert!(!direct.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
    assert_eq!(ui.sprite_size("GFX_ABC"), Some((120.0, 40.0)));
    assert_eq!(ui.original_ui_image_reads(), 0);
    button.sprite = None;
    button.background = Some("GFX_ABC".into());
    let mut explicit = Image::new(120, 40);
    ui.draw_element(&mut explicit, &button, r);
    assert!(!explicit.rgba.as_chunks::<4>().0.contains(&[255, 255, 255, 255]));
}

fn white_row_span(image: &Image) -> u32 {
    let mut rows =
        image.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| **p == [255, 255, 255, 255]).map(|(i, _)| i as u32 / image.width);
    let Some(first) = rows.next() else {
        return 0;
    };
    rows.next_back().unwrap_or(first) - first + 1
}
#[test]
fn placeholder_glyph_budget_is_in_actual_ui_logical_destination_pixels() {
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_ABC_big\t4096\t2048\t2\tplain\t0\t0\tfalse\nGFX_ABC_small\t128\t64\t2\tplain\t0\t0\tfalse\n";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap())));
    assert_eq!(ui.sprite_size("GFX_ABC_big"), Some((2048.0, 2048.0)));
    for (name, height, expect_label) in [
        ("GFX_ABC_big", 64.0, true),
        ("GFX_ABC_big", 512.0, true),
        ("GFX_ABC_big", 2048.0, false),
        ("GFX_ABC_small", 64.0, true),
        ("GFX_ABC_small", 128.0, true),
        ("GFX_ABC_small", 2048.0, false),
    ] {
        for offset in [0.0, 0.49] {
            let mut actual = Image::new(height as u32 + 4, height as u32 + 4);
            ui.draw_sprite(&mut actual, name, 2, Rect { x: offset, y: offset, w: height, h: height });
            let span = white_row_span(&actual);
            assert!(span <= 15, "{name} target={height} span={span}");
            assert_eq!(span > 0, expect_label, "normal-size genuine icon labels remain visible");
        }
    }
    assert!(ui.set_sprite_image_override("generated", "GFX_ABC_small", 2));
    let element = Element {
        kind: "icontype".into(),
        name: "generated".into(),
        size: (Len::Px(512.0), Len::Px(512.0)),
        scale: 1.0,
        ..Default::default()
    };
    let mut actual = Image::new(512, 512);
    ui.draw_element(&mut actual, &element, Rect { x: 0.0, y: 0.0, w: 512.0, h: 512.0 });
    assert!(white_row_span(&actual) <= 15);
    // A later caller-owned replacement must not be reinterpreted as art.
    let mut custom = Image::new(4, 4);
    custom.rgba.fill(255);
    ui.image_overrides.insert("generated".into(), Rc::new(custom));
    let mut actual = Image::new(512, 512);
    ui.draw_element(&mut actual, &element, Rect { x: 0.0, y: 0.0, w: 512.0, h: 512.0 });
    assert_eq!(white_row_span(&actual), 512);
}

#[test]
fn generated_override_inherits_caption_background_surface_and_keeps_true_icon_label() {
    let metadata = "name\twidth\theight\tframes\tkind\tborder_x\tborder_y\ttiling_center\nGFX_UNMAPPED\t128\t64\t2\tplain\t0\t0\tfalse\n";
    let mut ui = Ui::new(Path::new("missing"), GfxDb::default(), Loc { language: "l_english".into(), entries: Default::default() });
    ui.art = Some(Rc::new(RefCell::new(ArtResolver::new(ArtMode::Placeholder, Path::new("."), "", metadata).unwrap())));
    let r = Rect { x: 0.0, y: 0.0, w: 128.0, h: 64.0 };
    let mut element = Element {
        kind: "buttontype".into(),
        name: "caption_override".into(),
        font: Some("missing-font".into()),
        size: (Len::Px(128.0), Len::Px(64.0)),
        scale: 1.0,
        ..Default::default()
    };
    assert!(ui.set_sprite_image_override(&element.name, "GFX_UNMAPPED", 2));
    ui.text_overrides.insert(element.name.clone(), "Runtime caption".into());
    let mut captioned = Image::new(128, 64);
    ui.draw_element(&mut captioned, &element, r);
    assert_eq!(white_row_span(&captioned), 0, "generated captioned override must not contain a mnemonic beneath the caption");
    element.kind = "icontype".into();
    element.name = "panel_bg_override".into();
    element.font = None;
    assert!(ui.set_sprite_image_override(&element.name, "GFX_UNMAPPED", 1));
    let mut background = Image::new(128, 64);
    ui.draw_element(&mut background, &element, r);
    assert_eq!(white_row_span(&background), 0);
    element.name = "genuine_icon_override".into();
    assert!(ui.set_sprite_image_override(&element.name, "GFX_UNMAPPED", 2));
    let mut icon = Image::new(128, 64);
    ui.draw_element(&mut icon, &element, r);
    let span = white_row_span(&icon);
    assert!(span > 0 && span <= 15, "genuine icon overrides retain their bounded label");
}
