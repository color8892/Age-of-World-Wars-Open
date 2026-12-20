use super::*;
use crate::sim::{Agency, Operative, WarMode, World};
use std::sync::Arc;

fn fixture() -> World {
    let data = crate::testkit::grid_data(81, 27, &["AAA", "BBB", "CCC", "DDD", "EEE", "FFF", "GGG", "HHH", "III"], 0, 10);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(81, 27, 0)), &data, WarMode::None, 1.0);
    w.people.agency[0] =
        Some(Agency { created: true, operatives: vec![Operative { slot: 0, ready: true, ..Default::default() }], ..Default::default() });
    w
}
#[test]
fn operative_missions_gui_modal_selects_target_state_submits_and_recalls_real_command() {
    let mut w = fixture();
    let before = crate::testkit::world_bytes(&w);
    let q = OperativeMissionQueries::new(&w, 0);
    let mut state = OperativeMissionUi::open(0, Some(1), &q);
    state.click("intel_mission_kind_2", &q).unwrap();
    state.click("intel_mission_target_8", &q).unwrap();
    state.click("intel_mission_anchors_next", &q).unwrap();
    assert_eq!(state.anchor_page, 1);
    let anchor = q.anchors(8)[PAGE].state;
    state.click(&format!("intel_mission_anchor_{anchor}"), &q).unwrap();
    assert_eq!(state.draft.target, Some(8));
    assert_eq!(state.draft.state, Some(anchor));
    let command = state.click("intel_mission_assign", &q).unwrap().unwrap();
    assert_eq!(crate::testkit::world_bytes(&w), before, "modal drafts and plans are read only");
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    let q = OperativeMissionQueries::new(&w, 0);
    let mut state = OperativeMissionUi::open(0, Some(1), &q);
    let assigned = q.assigned(0).unwrap();
    assert_eq!(assigned.key, "diplomatic_pressure");
    assert_eq!(assigned.target, 8);
    assert_eq!(assigned.state, Some(anchor));
    assert!(state.click("intel_mission_assign", &q).is_err());
    let command = state.click("intel_mission_recall", &q).unwrap().unwrap();
    let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
    assert!(OperativeMissionQueries::new(&w, 0).assigned(0).is_none());
    let state = OperativeMissionUi::open(0, Some(8), &OperativeMissionQueries::new(&w, 0));
    w.people.agency[0].as_mut().unwrap().operatives[0].ready = false;
    assert!(OperativeMissionQueries::new(&w, 0).plan(&state.draft).is_err(), "stale ready-state never submits a command");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires installed original UI assets")]
fn operative_missions_gui_renders_actual_modal_choices_pages_and_saved_assignment_bilingually() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let base = fixture();
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, _) = super::super::new_ui(&dir, language);
        for (scene, kind, targets_page, anchors_page, assigned) in [
            ("trade", 1, 0, 0, false),
            ("counter", 0, 0, 0, false),
            ("pressure", 2, 0, 0, false),
            ("ideology-blocked", 3, 0, 0, false),
            ("target-page", 1, 1, 0, false),
            ("anchor-page", 1, 0, 1, false),
            ("assigned", 1, 0, 0, true),
        ] {
            let mut w = base.clone();
            let q = OperativeMissionQueries::new(&w, 0);
            let mut state = OperativeMissionUi::open(0, Some(1), &q);
            state.click(&format!("intel_mission_kind_{kind}"), &q).unwrap();
            state.target_page = targets_page;
            state.anchor_page = anchors_page;
            if assigned {
                let command = state.click("intel_mission_assign", &q).unwrap().unwrap();
                let _ = aoww_core::sim::world_commands::apply_commands(&mut w, &[command]);
                state = OperativeMissionUi::open(0, Some(1), &OperativeMissionQueries::new(&w, 0));
            }
            let before = crate::testkit::world_bytes(&w);
            let mut canvas = Image::new(width, height);
            draw(&mut ui, &mut canvas, &state, &OperativeMissionQueries::new(&w, 0));
            assert_eq!(crate::testkit::world_bytes(&w), before);
            assert!(ui.hits.iter().any(|h| h.name == "intel_mission_close"));
            assert!(ui.labels.iter().all(|(text, _)| !text.contains("ENGINE_INTEL_MISSION_")), "{language} {scene} missing localization");
            assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0
                && h.rect.y >= 0.0
                && h.rect.x + h.rect.w <= width as f32
                && h.rect.y + h.rect.h <= height as f32));
            assert_eq!(ui.hits.iter().any(|h| h.name == "intel_mission_recall"), assigned);
            assert_eq!(ui.hits.iter().any(|h| h.name == "intel_mission_assign"), kind != 3 && !assigned);
            if targets_page > 0 {
                assert!(ui.hits.iter().any(|h| h.name == "intel_mission_targets_prev"));
            }
            if anchors_page > 0 {
                assert!(ui.hits.iter().any(|h| h.name == "intel_mission_anchors_prev"));
            }
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                let file =
                    std::fs::File::create(std::path::Path::new(&out).join(format!("operative-mission-{scene}-{language}.png"))).unwrap();
                let mut enc = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
        }
    }
}
