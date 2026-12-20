use super::*;
use crate::gpu::deployment_ui;
use crate::sim::CountryId;
use crate::sim::{Command, WarMode, World};

#[test]
fn progressive_refit_text_distinguishes_type_xp_from_future_recruits() {
    let preview = designers::DivisionRefitPreview {
        divisions: 3,
        personnel_shortage: 4000,
        manpower_returned: 12,
        experience_retention: 0.625,
        training_reservations_reset: 2,
    };
    let lines = refit_lines(&preview, false);
    assert!(lines[0].contains("3 divisions") && lines[0].contains("4000 men missing") && lines[0].contains("12 returned"));
    assert!(lines[1].contains("62.5%") && lines[1].contains("on arrival"));
    assert!(lines[2].contains("2 training reservations reset"));
    let chinese = refit_lines(&preview, true);
    assert!(chinese[1].contains("實際新兵補入"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn progressive_refit_designer_draw_consumes_live_projection_and_clears_new_template() {
    let Some((w, player)) = world() else { return };
    let source = w.training_state.templates[player as usize].iter().position(|t| t.manpower_cost_from(&w.st.unit_data) > 0).unwrap() as u8;
    let draft = w.training_state.templates[player as usize][source as usize].clone();
    let state = DesignerUi::new(Some(source), draft, deployment_ui::PANEL);
    let preview = designers::DesignerQueries::new(&w, player).division_refit_preview(source, &state.draft).unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let mut ui = crate::assets::ui::Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    let data = || {
        DesignerData::new(
            &w.st.unit_data,
            &w.training_state.templates[player as usize],
            &w.st.defines,
            w.experience.army_experience[player as usize],
            &w.st.tech,
            &w.research.researched[player as usize],
            Some(designers::DesignerQueries::new(&w, player)),
        )
    };
    draw(&mut ui, &mut canvas, &state, data());
    for (i, expected) in refit_lines(&preview, false).iter().enumerate() {
        assert_eq!(ui.text_overrides.get(&format!("designer_refit_{i}")), Some(expected));
    }
    let new = DesignerUi::new(None, state.draft.clone(), deployment_ui::PANEL);
    draw(&mut ui, &mut canvas, &new, data());
    for i in 0..3 {
        assert!(!ui.text_overrides.contains_key(&format!("designer_refit_{i}")));
    }
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before);
}

#[test]
fn army_units_designer_recon_choices_share_one_slot_and_keep_the_ninth_bit() {
    let mut state = DesignerUi::new(None, DivisionTemplate::standard_infantry(), deployment_ui::PANEL);
    assert!(state.toggle_support(11));
    assert!(state.support_enabled(11));
    assert_eq!(state.draft.support_extra, 1 << 8);
    assert!(!state.toggle_support(2));
    assert!(!state.draft.recon);
    assert!(state.valid());
    assert!(state.toggle_support(11));
    assert!(state.toggle_support(2));
    assert!(!state.toggle_support(11));
    assert_eq!(state.draft.support_extra, 0);
}

fn world() -> Option<(World, u16)> {
    let (w, data) = crate::testkit::real_world(WarMode::None)?;
    Some((w, data.tag("GER").unwrap()))
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn save_copy_button_is_offered_only_for_an_existing_template() {
    let Some((w, owner)) = world() else { return };
    let mut t = DivisionTemplate { name: "Copy me".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "infantry")], &w.st.unit_data).unwrap();
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, _) = super::super::new_ui(&dir, "english");
    let mut canvas = Image::new(1280, 800);
    let researched = vec![true; w.st.tech.techs.len()];
    for (source, offered) in [(None, false), (Some(0u8), true)] {
        let state = DesignerUi::new(source, t.clone(), deployment_ui::PANEL);
        ui.clear_controls();
        draw(
            &mut ui,
            &mut canvas,
            &state,
            DesignerData::new(
                &w.st.unit_data,
                &[],
                &w.st.defines,
                50_000,
                &w.st.tech,
                &researched,
                Some(designers::DesignerQueries::new(&w, owner)),
            ),
        );
        assert_eq!(ui.hits.iter().any(|h| h.name == "designer_save_copy"), offered);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn new_family_picker_page_has_eligible_hits_and_keeps_locked_units_inert() {
    let Some((w, owner)) = world() else { return };
    let mut t = DivisionTemplate { name: "Family picker".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "infantry")], &w.st.unit_data).unwrap();
    let mut state = DesignerUi::new(None, t, deployment_ui::PANEL);
    state.line_cell = Some(5);
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (mut ui, _) = super::super::new_ui(&dir, "english");
    let mut canvas = Image::new(1280, 800);
    let mut researched = vec![true; w.st.tech.techs.len()];
    let pages = (DivisionTemplate::LINE_NAMES.len() - 1).div_ceil(22);
    let mut reached = std::collections::BTreeSet::new();
    for page in 0..pages {
        state.line_page = page;
        ui.clear_controls();
        draw(
            &mut ui,
            &mut canvas,
            &state,
            DesignerData::new(
                &w.st.unit_data,
                &[],
                &w.st.defines,
                50_000,
                &w.st.tech,
                &researched,
                Some(designers::DesignerQueries::new(&w, owner)),
            ),
        );
        assert_eq!(ui.hits.iter().any(|h| h.name == "designer_line_prev"), page > 0);
        assert_eq!(ui.hits.iter().any(|h| h.name == "designer_line_next"), page + 1 < pages);
        for code in 1..DivisionTemplate::LINE_NAMES.len() {
            let unit = w.st.unit_data.get(DivisionTemplate::LINE_NAMES[code]).unwrap();
            let eligible = unit.ordinary_template_available(&w.st.tech, &researched, &w.st.installed_dlcs);
            let hit = ui.hits.iter().any(|h| h.name == format!("designer_line_{code}"));
            assert_eq!(hit, (code - 1) / 22 == page && eligible, "page {page}: {}", unit.name);
            if hit {
                reached.insert(code);
            }
            if unit.allow_in_non_army_hq == Some(false) {
                assert!(!hit, "HQ-only units are never ordinary choices");
            }
        }
        assert!(ui.hits.iter().all(|h| h.rect.y + h.rect.h <= 800.0));
    }
    for code in 23..=44 {
        assert!(reached.contains(&code), "legacy family {} remains reachable on page 1", DivisionTemplate::LINE_NAMES[code]);
    }
    assert!(reached.contains(&45), "the new armored-car family is reachable on page 2");
    researched.fill(false);
    state.line_page = 1;
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &[],
            &w.st.defines,
            50_000,
            &w.st.tech,
            &researched,
            Some(designers::DesignerQueries::new(&w, owner)),
        ),
    );
    assert!(!ui.hits.iter().any(|h| h.name == "designer_line_23"), "unresearched mechanized infantry cannot be chosen");
    state.line_page = 2;
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &[],
            &w.st.defines,
            50_000,
            &w.st.tech,
            &researched,
            Some(designers::DesignerQueries::new(&w, owner)),
        ),
    );
    // The last two codes are the railway guns, which ordinary templates may use.
    for code in 46..DivisionTemplate::LINE_NAMES.len() - 2 {
        let unit = w.st.unit_data.get(DivisionTemplate::LINE_NAMES[code]).unwrap();
        assert!(unit.active == Some(false) || unit.allow_in_non_army_hq == Some(false));
        assert!(!ui.hits.iter().any(|h| h.name == format!("designer_line_{code}")), "inactive/HQ {} stays locked", unit.name);
    }
}

fn designer_hit_names(state: &DesignerUi, w: &World) -> Vec<String> {
    let mut ui = crate::assets::ui::Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = crate::assets::image::Image::new(1280, 800);
    let researched = vec![true; w.st.tech.techs.len()];
    draw(
        &mut ui,
        &mut canvas,
        state,
        DesignerData::new(&w.st.unit_data, &[], &w.st.defines, 0, &w.st.tech, &researched, Some(designers::DesignerQueries::new(w, 0))),
    );
    ui.hits.into_iter().map(|hit| hit.name).collect()
}

#[test]
fn the_priority_strip_and_the_foreign_equipment_checkbox_write_the_draft() {
    let mut state = DesignerUi::new(None, DivisionTemplate::standard_infantry(), deployment_ui::PANEL);
    assert_eq!(state.draft.priority, DivisionTemplate::PRIORITY_NORMAL, "a new template starts standard");
    assert!(!state.draft.foreign_equipment);
    state.set_priority(2);
    assert_eq!((state.draft.priority, state.draft.priority_label()), (DivisionTemplate::PRIORITY_HIGH, "高"));
    state.set_priority(0);
    assert_eq!(state.draft.priority_label(), "低");
    state.set_priority(9);
    assert_eq!(state.draft.priority, DivisionTemplate::PRIORITY_HIGH, "out of range clamps");
    state.toggle_foreign_equipment();
    assert!(state.draft.foreign_equipment);
    state.toggle_foreign_equipment();
    assert!(!state.draft.foreign_equipment);
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn grid_edits_preserve_positions_and_reject_groups_and_the_last_battalion_atomically() {
    let Some((w, _)) = world() else { return };
    let researched = vec![true; w.st.tech.techs.len()];
    let mut t = DivisionTemplate { name: "Grid".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "infantry")], &w.st.unit_data).unwrap();
    let mut state = DesignerUi::new(None, t, deployment_ui::PANEL);
    state.line_cell = Some(1);
    state.choose_line(3, &w.st.unit_data, &[], &w.st.tech, &researched).unwrap();
    assert_eq!(&state.draft.line_layout[..5], &[1, 3, 0, 0, 0]);
    let before = state.draft.clone();
    state.line_cell = Some(2);
    assert_eq!(state.choose_line(6, &w.st.unit_data, &[], &w.st.tech, &researched), Err("ENGINE_DESIGNER_COLUMN_GROUP"));
    assert_eq!(state.draft, before);
    state.line_cell = Some(1);
    state.choose_line(0, &w.st.unit_data, &[], &w.st.tech, &researched).unwrap();
    state.line_cell = Some(0);
    let before = state.draft.clone();
    assert_eq!(state.choose_line(0, &w.st.unit_data, &[], &w.st.tech, &researched), Err("ENGINE_DESIGNER_LAST_LINE"));
    assert_eq!(state.draft, before);
    assert_eq!(state.line_cell, Some(0), "failed edits keep the picker open");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn grid_picker_respects_technology_and_existing_locked_battalion_counts() {
    let Some((w, _)) = world() else { return };
    let researched = vec![false; w.st.tech.techs.len()];
    let mut state = DesignerUi::new(None, DivisionTemplate::standard_infantry(), deployment_ui::PANEL);
    state.line_cell = Some(15);
    assert_eq!(state.choose_line(6, &w.st.unit_data, &[], &w.st.tech, &researched), Err("ENGINE_DESIGNER_LINE_LOCKED"));
    let mut t = DivisionTemplate { name: "Existing tank".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "medium_armor"), (0, 1, "infantry")], &w.st.unit_data).unwrap_err();
    t.set_layout_cells(&[(0, 0, "medium_armor"), (1, 0, "infantry")], &w.st.unit_data).unwrap();
    let mut state = DesignerUi::new(Some(0), t.clone(), deployment_ui::PANEL);
    state.line_cell = Some(0);
    state.choose_line(6, &w.st.unit_data, &[t.clone()], &w.st.tech, &researched).unwrap();
    state.line_cell = Some(1);
    assert_eq!(
        state.choose_line(6, &w.st.unit_data, &[t], &w.st.tech, &researched),
        Err("ENGINE_DESIGNER_LINE_LOCKED"),
        "grandfathering does not allow more unresearched battalions"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn mixed_armor_grid_saves_cell_changes_for_the_displayed_xp_and_survives_a_save() {
    let Some((mut w, ger)) = world() else { return };
    w.research.researched[ger as usize].fill(true);
    w.experience.army_experience[ger as usize] = 50_000;
    let mut t = DivisionTemplate { name: "Mixed grid".into(), ..Default::default() };
    t.set_layout_cells(&[(0, 0, "infantry"), (1, 0, "light_armor"), (1, 1, "medium_armor")], &w.st.unit_data).unwrap();
    let source = w.training_state.templates[ger as usize].len() as u8;
    w.training_state.templates[ger as usize].push(t.clone());
    crate::testkit::refresh_fixture_template_combat(&mut w, ger);
    let mut state = DesignerUi::new(Some(source), t.clone(), deployment_ui::PANEL);
    state.line_cell = Some(6);
    state
        .choose_line(7, &w.st.unit_data, &w.training_state.templates[ger as usize], &w.st.tech, &w.research.researched[ger as usize])
        .unwrap();
    let cost = state.draft.save_xp_cost(&w.training_state.templates[ger as usize], Some(source as usize), &w.st.defines).unwrap();
    assert_eq!(cost, w.st.defines.division_change_cost_xp);
    assert_eq!(w.training_state.templates[ger as usize][source as usize], t, "draft editing does not mutate the live template");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source, template: state.draft.clone() })],
    );
    assert_eq!(w.experience.army_experience[ger as usize], 50_000 - cost * 100);
    assert_eq!(w.training_state.templates[ger as usize][source as usize].line_layout[6], 7);
    let dir = std::path::Path::new("target/verification/designer-grid-20261002");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("mixed-roundtrip.aoww");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let (mut loaded, _) = world().unwrap();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.training_state.templates[ger as usize][source as usize], state.draft);
    state.reset(Some(&t));
    assert_eq!(state.draft, t);
    assert!(state.line_cell.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn equipment_tab_uses_subunit_requirements_and_grid_display_does_not_charge_xp() {
    let Some((w, _)) = world() else { return };
    let state = DesignerUi::new(None, DivisionTemplate::standard_infantry(), deployment_ui::PANEL);
    let original = state.draft.clone();
    state.line_grid(&w.st.unit_data).unwrap();
    assert_eq!(state.draft, original);
    let needs: std::collections::BTreeMap<_, _> = state.equipment_needs(&w.st.unit_data).into_iter().collect();
    let infantry = w.st.unit_data.get("infantry").unwrap();
    let engineer = w.st.unit_data.get("engineer").unwrap();
    assert_eq!(needs["infantry_equipment"], infantry.need["infantry_equipment"] as i64 * 9 + engineer.need["infantry_equipment"] as i64);
    assert_eq!(needs["support_equipment"], engineer.need["support_equipment"] as i64);
    assert_eq!(
        needs["artillery_equipment"],
        w.st.unit_data.get("artillery_brigade").unwrap().need["artillery_equipment"] as i64
            + w.st.unit_data.get("artillery").unwrap().need["artillery_equipment"] as i64
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn explicit_special_and_mixed_armor_templates_never_offer_aggregate_count_controls() {
    let Some((w, _)) = world() else { return };
    let mut special = DivisionTemplate { name: "Airborne".into(), ..Default::default() };
    special.set_layout_cells(&[(0, 0, "paratrooper"), (0, 1, "paratrooper")], &w.st.unit_data).unwrap();
    let mut special_ui = DesignerUi::new(None, special, deployment_ui::PANEL);
    assert!(special_ui.valid(), "a pure special-forces line layout is a battle template");
    assert!(
        designers::division_subunits(&special_ui.draft).contains(&("paratrooper", 2)),
        "the GUI summary can list its explicit battalion count"
    );
    let special_layout = special_ui.draft.line_layout.clone();
    let hits = designer_hit_names(&special_ui, &w);
    assert!(
        !hits.iter().any(|hit| hit.starts_with("designer_minus_") || hit.starts_with("designer_plus_")),
        "explicit special cells have no aggregate count controls"
    );
    special_ui.adjust(0, 1);
    special_ui.adjust(3, -1);
    assert_eq!(special_ui.draft.line_layout, special_layout, "aggregate adjustment cannot discard explicit cells");
    assert!(special_ui.draft.layout_valid(&w.st.unit_data));

    let mut mixed = DivisionTemplate { name: "Mixed armor".into(), ..Default::default() };
    mixed.set_layout_cells(&[(0, 0, "light_armor"), (0, 1, "medium_armor"), (0, 2, "heavy_armor")], &w.st.unit_data).unwrap();
    assert!(mixed.mixed_armor());
    let mut mixed_ui = DesignerUi::new(None, mixed, deployment_ui::PANEL);
    assert!(mixed_ui.valid());
    let units = designers::division_subunits(&mixed_ui.draft);
    for name in ["light_armor", "medium_armor", "heavy_armor"] {
        assert!(units.contains(&(name, 1)), "the GUI summary includes {name}");
    }
    let mixed_layout = mixed_ui.draft.line_layout.clone();
    let hits = designer_hit_names(&mixed_ui, &w);
    assert!(
        !hits.iter().any(|hit| hit.starts_with("designer_minus_") || hit.starts_with("designer_plus_")),
        "mixed armor families have no aggregate count controls"
    );
    mixed_ui.adjust(3, 1);
    mixed_ui.adjust(3, -1);
    assert_eq!(mixed_ui.draft.line_layout, mixed_layout, "aggregate adjustment cannot discard mixed armor family cells");
    assert!(mixed_ui.draft.layout_valid(&w.st.unit_data));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn empty_and_inconsistent_templates_are_invalid_while_pure_special_is_valid() {
    let Some((w, _)) = world() else { return };
    let empty = DesignerUi::new(None, DivisionTemplate { name: "Empty".into(), ..Default::default() }, deployment_ui::PANEL);
    assert!(!empty.valid(), "a name without any line battalion cannot be saved");

    let mut inconsistent = DivisionTemplate { name: "Inconsistent".into(), ..Default::default() };
    inconsistent.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    inconsistent.infantry_battalions = 1;
    let inconsistent = DesignerUi::new(None, inconsistent, deployment_ui::PANEL);
    assert!(!inconsistent.valid(), "summary counters that disagree with explicit cells cannot be saved");

    let mut special = DivisionTemplate { name: "Special".into(), ..Default::default() };
    special.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    assert!(DesignerUi::new(None, special, deployment_ui::PANEL).valid());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn name_support_priority_and_old_aggregate_edits_survive_template_saves() {
    let Some((mut w, ger)) = world() else { return };
    w.research.researched[ger as usize].fill(true);
    w.experience.army_experience[ger as usize] = 50_000;

    let mut legacy = DivisionTemplate::standard_infantry();
    legacy.name = "Old aggregate".into();
    let index = w.training_state.templates[ger as usize].len() as u8;
    w.training_state.templates[ger as usize].push(legacy);
    let mut state = DesignerUi::new(Some(index), w.training_state.templates[ger as usize][index as usize].clone(), deployment_ui::PANEL);
    state.adjust(0, 1);
    state.toggle_support(1);
    state.set_priority(2);
    state.draft.name = "Edited aggregate".into();
    assert!(state.draft.line_layout.is_empty(), "an old aggregate remains in the count editor");
    assert!(state.valid());
    let saved = state.draft.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index, template: saved.clone() })],
    );
    let edited = &w.training_state.templates[ger as usize][index as usize];
    assert_eq!(
        (edited.name.as_str(), edited.infantry_battalions, edited.engineer, edited.priority),
        ("Edited aggregate", 10, false, DivisionTemplate::PRIORITY_HIGH)
    );
    assert!(edited.line_layout.is_empty(), "the legacy aggregate remains editable after saving");

    let mut special = DivisionTemplate { name: "Special save".into(), ..Default::default() };
    special.set_layout_cells(&[(0, 0, "paratrooper")], &w.st.unit_data).unwrap();
    let mut state = DesignerUi::new(None, special, deployment_ui::PANEL);
    state.toggle_support(1);
    state.set_priority(0);
    state.draft.name = "Saved special".into();
    assert!(state.valid());
    let saved = state.draft.clone();
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: saved.clone() })],
    );
    let saved_special = w.training_state.templates[ger as usize].last().unwrap();
    assert_eq!(
        (saved_special.name.as_str(), saved_special.engineer, saved_special.priority),
        ("Saved special", true, DivisionTemplate::PRIORITY_LOW)
    );
    assert_eq!(saved_special.line_layout, saved.line_layout, "explicit cells survive creation");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn every_extra_support_company_can_be_added_and_saved_from_the_designer() {
    let Some((mut w, ger)) = world() else { return };
    assert_eq!(&SUPPORT_NAMES[3..14], &DivisionTemplate::EXTRA_SUPPORT);
    w.research.researched[ger as usize].fill(true);
    w.experience.army_experience[ger as usize] = 50_000;
    for (i, name) in DivisionTemplate::EXTRA_SUPPORT.iter().enumerate() {
        let mut base = DivisionTemplate::standard_infantry();
        base.support_artillery = false;
        base.engineer = false;
        base.recon = false;
        let mut state = DesignerUi::new(None, base.clone(), deployment_ui::PANEL);
        state.draft.name = format!("GUI {name}");
        assert!(state.toggle_support(i + 3));
        assert!(state.support_enabled(i + 3));
        assert!(state.draft.has_extra_support(name));
        assert!(state.valid());
        if *name == "super_heavy_armor" {
            let mut ui = crate::assets::ui::Ui::new(
                std::path::Path::new("."),
                crate::assets::gfx::GfxDb::default(),
                crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
            );
            let mut canvas = crate::assets::image::Image::new(1280, 800);
            draw(
                &mut ui,
                &mut canvas,
                &state,
                DesignerData::new(
                    &w.st.unit_data,
                    &w.training_state.templates[ger as usize],
                    &w.st.defines,
                    w.experience.army_experience[ger as usize],
                    &w.st.tech,
                    &w.research.researched[ger as usize],
                    Some(designers::DesignerQueries::new(&w, ger)),
                ),
            );
            let hit = ui.hits.iter().find(|h| h.name == "designer_support_13").expect("unlocked super-heavy company has a GUI hit");
            assert!(hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.x + hit.rect.w <= 1280.0 && hit.rect.y + hit.rect.h <= 800.0);
        }
        let n = w.training_state.templates[ger as usize].len();
        let _ = aoww_core::sim::world_commands::apply_commands(
            &mut w,
            &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: state.draft.clone() })],
        );
        assert_eq!(w.training_state.templates[ger as usize].len(), n + 1);
        assert_eq!(w.training_state.templates[ger as usize][n].support_extra, 1 << i);
        state.reset(Some(&base));
        assert_eq!(state.draft.support_extra, 0, "reset discards the support edit");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; final combined verification")]
fn native_extended_support_pages_preserve_high_ids_locking_removal_and_strict_save() {
    let Some((mut w, ger)) = world() else { return };
    assert_eq!(&SUPPORT_NAMES[14..], &DivisionTemplate::EXTENDED_SUPPORT);
    assert_eq!(DivisionTemplate::EXTENDED_SUPPORT.len(), 54);
    w.research.researched[ger as usize].fill(true);
    w.experience.army_experience[ger as usize] = 50_000;
    let all = w.research.researched[ger as usize].clone();
    let locked = vec![false; all.len()];
    let mut base = DivisionTemplate { name: "Extended GUI".into(), ..Default::default() };
    base.set_layout_cells(&[(0, 0, "infantry")], &w.st.unit_data).unwrap();
    let mut ui = crate::assets::ui::Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = Image::new(1280, 800);
    let pages = SUPPORT_NAMES.len().div_ceil(14);
    let mut high_locked_choice = None;
    let mut hq_rejected = 0;
    let mut inactive_rejected = 0;
    for (bit, name) in DivisionTemplate::EXTENDED_SUPPORT.iter().enumerate() {
        let index = bit + 14;
        let unit = w.st.unit_data.get(name).unwrap();
        let eligible = unit.ordinary_template_available(&w.st.tech, &all, &w.st.installed_dlcs);
        let mut state = DesignerUi::new(None, base.clone(), deployment_ui::PANEL);
        state.support_page = index / 14;
        ui.clear_controls();
        draw(
            &mut ui,
            &mut canvas,
            &state,
            DesignerData::new(
                &w.st.unit_data,
                &[],
                &w.st.defines,
                50_000,
                &w.st.tech,
                &all,
                Some(designers::DesignerQueries::new(&w, ger)),
            ),
        );
        assert_eq!(
            ui.hits.iter().any(|h| h.name == format!("designer_support_{index}")),
            eligible,
            "page {} / index {index}: {name}",
            state.support_page
        );
        assert_eq!(ui.hits.iter().any(|h| h.name == "designer_support_prev"), state.support_page > 0);
        assert_eq!(ui.hits.iter().any(|h| h.name == "designer_support_next"), state.support_page + 1 < pages);
        for hit in &ui.hits {
            if let Some(id) = hit.name.strip_prefix("designer_support_").and_then(|s| s.parse::<usize>().ok()) {
                assert_eq!(id / 14, state.support_page, "support controls cannot leak from another page");
                assert!(hit.rect.x >= 0.0 && hit.rect.y >= 0.0 && hit.rect.x + hit.rect.w <= 1280.0 && hit.rect.y + hit.rect.h <= 800.0);
            }
        }
        if unit.allow_in_non_army_hq == Some(false) {
            assert!(!eligible);
            hq_rejected += 1;
        }
        ui.clear_controls();
        draw(
            &mut ui,
            &mut canvas,
            &state,
            DesignerData::new(
                &w.st.unit_data,
                &[],
                &w.st.defines,
                50_000,
                &w.st.tech,
                &locked,
                Some(designers::DesignerQueries::new(&w, ger)),
            ),
        );
        let locked_eligible = unit.ordinary_template_available(&w.st.tech, &locked, &w.st.installed_dlcs);
        assert_eq!(ui.hits.iter().any(|h| h.name == format!("designer_support_{index}")), locked_eligible, "unresearched {name}");
        if unit.active == Some(false) {
            assert!(!locked_eligible);
            inactive_rejected += 1;
        }
        if eligible && !locked_eligible && bit >= 32 {
            high_locked_choice = Some(index);
        }
        // Draft bit operations retain every identity, even those without an add hit.
        // Qualification is independently enforced by the real query/command path.
        assert!(state.toggle_support(index));
        assert_eq!(state.draft.support_extended, 1u64 << bit, "{name} must not alias a low bit");
        assert_eq!(state.draft.support_extra, 0);
        assert!(state.support_enabled(index));
        assert!(state.toggle_support(index));
        assert_eq!(state.draft, base);
    }
    assert!(hq_rejected > 0 && inactive_rejected > 0);
    let index = high_locked_choice.expect("a real high-bit support has researched/unresearched GUI states");
    let bit = index - 14;
    let mut state = DesignerUi::new(None, base.clone(), deployment_ui::PANEL);
    state.support_page = index / 14;
    assert!(state.toggle_support(index));
    assert!(state.valid());
    let source = w.training_state.templates[ger as usize].len() as u8;
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::CreateTemplate { owner: CountryId(ger), template: state.draft.clone() })],
    );
    assert_eq!(w.training_state.templates[ger as usize].len(), source as usize + 1);
    let assigned_id = w.training_state.templates[ger as usize][source as usize].id;
    assert_ne!(assigned_id, 0, "successful creation assigns a live template identity");
    state.draft.id = assigned_id;
    assert_eq!(w.training_state.templates[ger as usize][source as usize], state.draft);
    assert_eq!(state.draft.support_extended, 1u64 << bit);
    let dir = std::path::Path::new("target/verification/designer-extended-v164");
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("high-support.aoww");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let mut loaded = w.clone();
    aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
    assert_eq!(loaded.training_state.templates[ger as usize][source as usize], state.draft);
    // The production writer rejects undeclared extended bits instead of dropping them.
    use crate::save::Saveable;
    let mut invalid = state.draft.clone();
    invalid.support_extended |= 1u64 << 54;
    let mut writer = crate::save::Bin::writer();
    invalid.state(&mut writer);
    assert!(writer.written().is_err());
    w.research.researched[ger as usize].fill(false);
    state.source = Some(source);
    state.draft.name = "Kept locked high support".into();
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &w.training_state.templates[ger as usize],
            &w.st.defines,
            w.experience.army_experience[ger as usize],
            &w.st.tech,
            &w.research.researched[ger as usize],
            Some(designers::DesignerQueries::new(&w, ger)),
        ),
    );
    assert!(ui.hits.iter().any(|h| h.name == format!("designer_support_{index}")), "a held locked high-bit support stays removable");
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source, template: state.draft.clone() })],
    );
    assert_eq!(w.training_state.templates[ger as usize][source as usize], state.draft, "retaining the source's locked support is legal");
    assert!(state.toggle_support(index));
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &w.training_state.templates[ger as usize],
            &w.st.defines,
            w.experience.army_experience[ger as usize],
            &w.st.tech,
            &w.research.researched[ger as usize],
            Some(designers::DesignerQueries::new(&w, ger)),
        ),
    );
    assert!(
        ui.hits.iter().any(|h| h.name == format!("designer_support_{index}")),
        "the uncommitted draft can undo removal of retained support"
    );
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source, template: state.draft.clone() })],
    );
    assert_eq!(w.training_state.templates[ger as usize][source as usize].support_extended, 0);
    ui.clear_controls();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &w.training_state.templates[ger as usize],
            &w.st.defines,
            w.experience.army_experience[ger as usize],
            &w.st.tech,
            &w.research.researched[ger as usize],
            Some(designers::DesignerQueries::new(&w, ger)),
        ),
    );
    assert!(!ui.hits.iter().any(|h| h.name == format!("designer_support_{index}")), "committed removal does not regain a locked add hit");
    let before = crate::testkit::world_bytes(&w);
    assert!(state.toggle_support(index));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[Command::Army(crate::sim::ArmyCommand::UpdateTemplate { owner: CountryId(ger), index: source, template: state.draft })],
    );
    assert_eq!(crate::testkit::world_bytes(&w), before, "re-adding the now-unresearched high identity is atomically rejected");
}

#[test]
fn support_limit_blocks_additions_but_allows_repairing_legacy_templates() {
    let mut base = DivisionTemplate::standard_infantry();
    base.support_artillery = false;
    base.engineer = false;
    base.recon = false;
    base.support_extra = 0b1_1111;
    let mut state = DesignerUi::new(None, base, deployment_ui::PANEL);
    assert!(state.valid());
    assert!(!state.toggle_support(8), "a sixth company is refused");
    assert_eq!(state.draft.support_extra, 0b1_1111);
    assert!(state.toggle_support(3), "an existing company can be removed");
    assert!(state.toggle_support(8), "its slot can be reused");
    assert_eq!(state.draft.support_slots_used(), 5);
    state.draft.support_extra = 0xff;
    assert!(!state.valid(), "over-limit legacy templates cannot claim to save");
    for i in 3..11 {
        assert!(state.toggle_support(i));
    }
    assert!(state.valid());
    let support_only = DivisionTemplate { name: "Support only".into(), support_extra: 1 << 3, ..Default::default() };
    assert!(!DesignerUi::new(None, support_only, deployment_ui::PANEL).valid(), "support companies are not line battalions");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn locked_supports_have_no_add_hit_but_existing_locked_supports_can_be_kept() {
    let Some((w, _)) = world() else { return };
    let mut t = DivisionTemplate::standard_infantry();
    t.support_extra = 0;
    let mut state = DesignerUi::new(None, t.clone(), deployment_ui::PANEL);
    let researched = vec![false; w.st.tech.techs.len()];
    let mut ui = crate::assets::ui::Ui::new(
        std::path::Path::new("."),
        crate::assets::gfx::GfxDb::default(),
        crate::assets::loc::Loc { language: "l_english".into(), entries: Default::default() },
    );
    let mut canvas = crate::assets::image::Image::new(1280, 800);
    assert!(!state.support_unlocked(6, &[], &w.st.tech, &researched));
    assert!(!state.support_unlocked(13, &[], &w.st.tech, &researched));
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(&w.st.unit_data, &[], &w.st.defines, 0, &w.st.tech, &researched, Some(designers::DesignerQueries::new(&w, 0))),
    );
    assert!(!ui.hits.iter().any(|h| h.name == "designer_support_6"));
    assert!(!ui.hits.iter().any(|h| h.name == "designer_support_13"));
    t.support_extra = 1 << 3;
    state = DesignerUi::new(Some(0), t.clone(), deployment_ui::PANEL);
    assert!(state.support_unlocked(6, &[t.clone()], &w.st.tech, &researched));
    assert!(state.toggle_support(6));
    assert!(state.support_unlocked(6, &[t], &w.st.tech, &researched), "the original source permits re-adding its own company");
    let mut heavy = DivisionTemplate::standard_infantry();
    heavy.support_extra = 1 << 10;
    state = DesignerUi::new(Some(0), heavy.clone(), deployment_ui::PANEL);
    assert!(state.support_unlocked(13, &[heavy.clone()], &w.st.tech, &researched));
    ui.hits.clear();
    draw(
        &mut ui,
        &mut canvas,
        &state,
        DesignerData::new(
            &w.st.unit_data,
            &[heavy.clone()],
            &w.st.defines,
            0,
            &w.st.tech,
            &researched,
            Some(designers::DesignerQueries::new(&w, 0)),
        ),
    );
    assert!(ui.hits.iter().any(|h| h.name == "designer_support_13"), "an existing locked company remains removable");
    assert!(state.toggle_support(13));
    assert!(state.support_unlocked(13, &[heavy], &w.st.tech, &researched), "the source allows re-adding its own company");
}

#[test]
#[ignore = "writes disposable save fixtures for manual GUI acceptance"]
fn write_support_designer_gui_scenarios() {
    let Some((mut w, ger)) = world() else { return };
    let path = std::path::Path::new("target/verification/designer-gui-20261002");
    std::fs::create_dir_all(path).unwrap();
    aoww_core::sim::save_state::save_to(&w, &path.join("locked.aoww")).unwrap();
    w.research.researched[ger as usize].fill(true);
    w.experience.army_experience[ger as usize] = 50_000;
    let mut t = DivisionTemplate::standard_infantry();
    t.name = "GUI Support Test".into();
    t.support_artillery = false;
    t.engineer = false;
    t.recon = false;
    t.support_extra = 0;
    w.training_state.templates[ger as usize].insert(0, t);
    crate::testkit::refresh_fixture_template_combat(&mut w, ger);
    aoww_core::sim::save_state::save_to(&w, &path.join("unlocked.aoww")).unwrap();
}
