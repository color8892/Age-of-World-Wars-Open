use super::*;
use crate::sim::WarMode;

fn fixture() -> Option<(World, u16, AirUi)> {
    let (mut w, data) = crate::testkit::real_world(WarMode::None)?;
    let owner = data.tag("GER").unwrap();
    let c = owner as usize;
    for (i, t) in w.st.tech.techs.iter().enumerate() {
        if t.enables.iter().any(|e| e == "small_plane_airframe_1")
            || t.enables_modules.iter().any(|m| m == "light_mg_2x" || m == "engine_1_1x")
        {
            w.research.researched[c][i] = true;
        }
    }
    w.air.experience[c] = 5_000;
    let mut state = AirUi::open(&DesignerQueries::new(&w, owner));
    state
        .click(
            &DesignerQueries::new(&w, owner),
            &format!(
                "air_frame_{}",
                AirUi::airframes(&DesignerQueries::new(&w, owner)).iter().position(|f| f == "small_plane_airframe_1").unwrap()
            ),
        )
        .unwrap();
    state.name = "GUI test fighter".into();
    Some((w, owner, state))
}

fn mio_fixture() -> Option<(World, u16, AirUi)> {
    let (mut w, owner, mut state) = fixture()?;
    let st = std::sync::Arc::make_mut(&mut w.st);
    std::sync::Arc::make_mut(&mut st.defines).mio_design_team_change_xp_cost = 7.0;
    let mut data = st.mio.as_ref().clone();
    // Preserve the real world's stable organization references while making
    // the list deterministic for pagination and fee assertions.
    let (unavailable, _) = crate::pdx::parse("always = no");
    for org in &mut data.organizations {
        org.available = Some(crate::pdx::Script::from_block(&unavailable, &Default::default()));
    }
    let base = data.organizations.len() as u16;
    for i in 0..10 {
        let token = format!("quick_air_{i}");
        data.by_token.insert(token.clone(), base + i);
        data.organizations.push(crate::mio::MioDef {
            token,
            name: Some(format!("Aircraft team {i}")),
            equipment_type: vec!["small_plane_airframe".into()],
            initial_trait: Some(crate::mio::MioTrait {
                equipment_bonus: vec![("air_attack".into(), 0.1 * (i + 1) as f32)],
                ..Default::default()
            }),
            ..Default::default()
        });
    }
    data.by_token.insert("quick_tanks".into(), base + 10);
    data.organizations.push(crate::mio::MioDef { token: "quick_tanks".into(), equipment_type: vec!["armor".into()], ..Default::default() });
    data.by_token.insert("quick_foreign".into(), base + 11);
    data.organizations.push(crate::mio::MioDef {
        token: "quick_foreign".into(),
        equipment_type: vec!["small_plane_airframe".into()],
        ..Default::default()
    });
    st.mio = std::sync::Arc::new(data);
    w.production.mio.mios.extend((base..base + 11).map(|org| crate::sim::MioInstance {
        country: owner,
        org,
        policy_initialized: true,
        ..Default::default()
    }));
    let foreign = if owner == 0 { 1 } else { 0 };
    w.production.mio.mios.push(crate::sim::MioInstance {
        country: foreign,
        org: base + 11,
        policy_initialized: true,
        ..Default::default()
    });
    w.production.mio.mios.sort_by_key(|m| (m.country, m.org));
    w.air.experience[owner as usize] = w.st.defines.branch_experience_caps[1];
    state.click(&DesignerQueries::new(&w, owner), "air_slot_fixed_main_weapon_slot").unwrap();
    state.click(&DesignerQueries::new(&w, owner), "air_module_pick_light_mg_2x").unwrap();
    Some((w, owner, state))
}

fn apply(w: &mut World, owner: u16, action: &Action) {
    if let Ok(Some(command)) = crate::player::plan(w, owner, action) {
        let _ = aoww_core::sim::world_commands::apply_commands(w, &[command]);
    }
}

fn save_draft(w: &mut World, owner: u16, state: &mut AirUi) -> u32 {
    let before = crate::testkit::world_bytes(w);
    let preview = state.preview(&DesignerQueries::new(w, owner)).unwrap();
    let xp = w.air.experience[owner as usize];
    let action = state.click(&DesignerQueries::new(w, owner), "air_save").unwrap().unwrap();
    assert_eq!(crate::testkit::world_bytes(w), before, "drafting cannot mutate the simulation");
    let id = w.equipment.next_design_id;
    apply(w, owner, &action);
    assert_eq!(w.air.experience[owner as usize] as i64, xp as i64 - preview.xp_cost_hundredths.unwrap());
    let design = aoww_core::sim::equipment_designs::equipment_design(w, aoww_types::CountryId(owner), id)
        .expect("the GUI command created this model");
    assert_eq!(design.name, state.name.trim());
    id
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn quick_completion_air_gui_derives_inherits_switches_mio_and_persists_actual_models() {
    let Some((mut w, owner, mut state)) = mio_fixture() else { return };
    let unassigned = state.preview(&DesignerQueries::new(&w, owner)).unwrap();
    state.click(&DesignerQueries::new(&w, owner), "air_mio").unwrap();
    assert!(state.choosing_mio);
    assert_eq!(DesignerQueries::new(&w, owner).air_mios(&state.draft).len(), 10);
    assert!(state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_tanks").is_err());
    assert!(state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_foreign").is_err());
    state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_air_0").unwrap();
    let assigned = state.preview(&DesignerQueries::new(&w, owner)).unwrap();
    assert_eq!(assigned.xp_cost_hundredths.unwrap() - unassigned.xp_cost_hundredths.unwrap(), 700);
    assert!(assigned.stat_preview.as_ref().unwrap().totals["air_attack"] > unassigned.stat_preview.as_ref().unwrap().totals["air_attack"]);
    let parent = save_draft(&mut w, owner, &mut state);
    let original = aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), parent).unwrap().clone();
    state.click(&DesignerQueries::new(&w, owner), "air_derive").unwrap();
    state.click(&DesignerQueries::new(&w, owner), &format!("air_parent_{parent}")).unwrap();
    assert_eq!(state.parent, Some(parent));
    assert!(state.mio.is_none(), "default means inherit the parent's team");
    assert_eq!(DesignerQueries::new(&w, owner).air_mio_label(&state.draft).as_deref(), Some("Aircraft team 0"));
    assert_eq!(state.preview(&DesignerQueries::new(&w, owner)).unwrap().xp_cost_hundredths, Some(0));
    let inherited = save_draft(&mut w, owner, &mut state);
    assert_eq!(w.air.air_service.aircraft_design_profiles.iter().find(|p| p.design == inherited).unwrap().parent, parent);
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), inherited).unwrap().design_team,
        original.design_team
    );
    state.click(&DesignerQueries::new(&w, owner), "air_reset").unwrap();
    state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_air_1").unwrap();
    assert_eq!(state.preview(&DesignerQueries::new(&w, owner)).unwrap().xp_cost_hundredths, Some(700));
    let switched = save_draft(&mut w, owner, &mut state);
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), switched).unwrap().design_team,
        Some(w.st.mio.by_token["quick_air_1"])
    );
    assert_eq!(
        aoww_core::sim::equipment_designs::equipment_design(&w, aoww_types::CountryId(owner), parent).unwrap().mio_equipment_bonus,
        original.mio_equipment_bonus
    );
    state.click(&DesignerQueries::new(&w, owner), "air_reset").unwrap();
    assert!(state.mio.is_none());
    state.click(&DesignerQueries::new(&w, owner), "air_slot_engine_type_slot").unwrap();
    // Module selection uses the same technology gate as submission.
    assert!(state.click(&DesignerQueries::new(&w, owner), "air_module_pick_engine_4_1x").is_err());
    state.click(&DesignerQueries::new(&w, owner), "air_module_back").unwrap();
    w.air.experience[owner as usize] = 0;
    state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_air_1").unwrap();
    assert_eq!(state.command(&DesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_AIR_XP_LOW");
    state.click(&DesignerQueries::new(&w, owner), "air_mio_default").unwrap();
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_ok(), "unchanged inherited designs cost no XP");
    state.name = format!(" {} ", original.name);
    assert_eq!(state.command(&DesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_TANK_DUPLICATE");
    state.name = " ".into();
    assert_eq!(state.command(&DesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_TANK_NAME_EMPTY");
    let foreign = if owner == 0 { 1 } else { 0 };
    assert!(state.click(&DesignerQueries::new(&w, foreign), &format!("air_parent_{parent}")).is_err());
    let retired = w.equipment.equipment_designs[owner as usize].iter_mut().find(|d| d.id == parent).unwrap();
    retired.retired = true;
    retired.obsolete = true;
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_err());
    let path = crate::testkit::TempSave::new("quick-air");
    aoww_core::sim::save_state::save_to(&w, &path).unwrap();
    let before = crate::testkit::world_bytes(&w);
    let mut restored = w.clone();
    aoww_core::sim::save_state::load_from(&mut restored, &path).unwrap();
    assert_eq!(crate::testkit::world_bytes(&restored), before);
    state.click(&DesignerQueries::new(&w, owner), "air_new").unwrap();
    assert!(!state.deriving && state.parent.is_none() && state.mio.is_none());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn quick_completion_air_gui_renders_derived_models_and_paginated_mio_in_both_languages() {
    let Some((mut w, owner, mut state)) = mio_fixture() else { return };
    state.click(&DesignerQueries::new(&w, owner), "air_mio_pick_quick_air_0").unwrap();
    let parent = save_draft(&mut w, owner, &mut state);
    for _ in 0..10 {
        state.click(&DesignerQueries::new(&w, owner), &format!("air_parent_{parent}")).unwrap();
        save_draft(&mut w, owner, &mut state);
    }
    state.click(&DesignerQueries::new(&w, owner), "air_reset").unwrap();
    let Some(dir) = crate::testkit::game_dir() else { return };
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, _) = super::super::new_ui(&dir, language);
        for (name, mio, page) in [("derived", false, 0), ("derived-page", false, 1), ("mio", true, 0), ("mio-page", true, 1)] {
            let mut draft = state.clone();
            draft.choosing_mio = mio;
            if mio {
                draft.page = page;
            } else {
                draft.bases_page = page;
            }
            let mut canvas = Image::new(width, height);
            draw(&mut ui, &mut canvas, &draft, &DesignerQueries::new(&w, owner));
            assert!(ui.hits.iter().all(|h| h.name == "air_background"
                || (h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= width as f32 && h.rect.y + h.rect.h <= height as f32)));
            if mio {
                assert!(ui.hits.iter().any(|h| h.name == "air_mio_default"));
                assert!(ui.hits.iter().any(|h| h.name == if page == 0 { "air_module_next" } else { "air_module_prev" }));
                assert!(ui.hits.iter().any(|h| h.name == format!("air_mio_pick_quick_air_{}", page * PAGE)));
            } else {
                assert!(ui.hits.iter().any(|h| h.name == "air_save"));
                assert!(ui.hits.iter().any(|h| h.name == if page == 0 { "air_list_next" } else { "air_list_prev" }));
            }
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                let file = std::fs::File::create(std::path::Path::new(&out).join(format!("air-{name}-{language}.png"))).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_draft_is_priced_picked_saved_and_refused_without_experience() {
    let Some((mut w, owner, mut state)) = fixture() else { return };
    assert!(state.command(&DesignerQueries::new(&w, owner)).is_err(), "the required weapon slot is empty");
    state.click(&DesignerQueries::new(&w, owner), "air_slot_fixed_main_weapon_slot").unwrap();
    assert!(state.candidates(&DesignerQueries::new(&w, owner)).iter().any(|(m, unlocked)| m == "light_mg_2x" && *unlocked));
    assert!(state.click(&DesignerQueries::new(&w, owner), "air_module_pick_no_such_module").is_err());
    state.click(&DesignerQueries::new(&w, owner), "air_module_pick_light_mg_2x").unwrap();
    let before = aoww_core::sim::world_day::checksum(&w);
    let preview = state.preview(&DesignerQueries::new(&w, owner)).unwrap();
    assert_eq!(aoww_core::sim::world_day::checksum(&w), before, "staging and preview are read-only");
    assert!(preview.committable);
    let xp = w.air.experience[owner as usize];
    let action = state.click(&DesignerQueries::new(&w, owner), "air_save").unwrap().unwrap();
    apply(&mut w, owner, &action);
    assert_eq!(w.air.experience[owner as usize] as i64, xp as i64 - preview.xp_cost_hundredths.unwrap());
    let design = w.equipment.equipment_designs[owner as usize].last().unwrap();
    assert_eq!(design.name, "GUI test fighter");
    assert_eq!(design.plan.modules.get("fixed_main_weapon_slot").map(String::as_str), Some("light_mg_2x"));
    // The same name again, and a draft without experience, are both refused in the screen.
    assert_eq!(state.command(&DesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_TANK_DUPLICATE");
    state.name = "Another".into();
    w.air.experience[owner as usize] = 0;
    assert_eq!(state.command(&DesignerQueries::new(&w, owner)).unwrap_err(), "ENGINE_AIR_XP_LOW");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_locked_airframe_cannot_be_chosen_and_the_screen_draws_with_the_original_art() {
    let Some((w, owner, mut state)) = fixture() else { return };
    let frames = AirUi::airframes(&DesignerQueries::new(&w, owner));
    let locked =
        frames.iter().position(|f| !DesignerQueries::new(&w, owner).design_type_unlocked(f)).expect("some airframe is locked at the start");
    assert_eq!(state.click(&DesignerQueries::new(&w, owner), &format!("air_frame_{locked}")).unwrap_err(), "ENGINE_TANK_LOCKED");
    let Some(dir) = crate::testkit::game_dir() else { return };
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, _) = super::super::new_ui(&dir, language);
        for (name, slot) in [("slots", None), ("modules", Some("fixed_main_weapon_slot"))] {
            let mut draft = state.clone();
            draft.slot = slot.map(str::to_owned);
            let mut canvas = Image::new(width, height);
            draw(&mut ui, &mut canvas, &draft, &DesignerQueries::new(&w, owner));
            assert!(ui.hits.iter().all(|h| h.name == "air_background" || h.rect.y + h.rect.h <= height as f32), "{language} {name}");
            assert!(ui.hits.iter().any(|h| h.name == "air_close"));
            if slot.is_none() {
                assert!(ui.hits.iter().any(|h| h.name == "air_slot_fixed_main_weapon_slot"));
                assert!(!ui.hits.iter().any(|h| h.name == "air_save"), "an incomplete draft cannot be saved");
            } else {
                assert!(ui.hits.iter().any(|h| h.name.starts_with("air_module_pick_")), "{language}: modules can be picked");
            }
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                let file = std::fs::File::create(std::path::Path::new(&out).join(format!("air-{name}-{language}.png"))).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
        }
    }
}
