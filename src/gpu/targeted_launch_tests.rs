//! Targeted launch mapping, localized qualifications and real-asset state-target rendering.
use super::*;
use crate::sim::CountryId;
use crate::sim::{Command, TargetedFeedback, WarMode};
use crate::targeted_decision_candidates::TargetId;
use std::sync::Arc;

#[test]
fn targeted_launch_button_routes_the_selected_target_and_live_backend_refuses_a_double_click() {
    let data = crate::testkit::grid_data(18, 6, &["AAA", "BBB", "CCC"], 2, 20);
    let mut w = crate::sim::new_world(Arc::new(crate::testkit::grid_map(18, 6, 0)), &data, WarMode::None, 1.0);
    Arc::get_mut(&mut w.st).unwrap().targeted_decisions = Arc::new(crate::targeted_decision_data::TargetedDecisionData::from_str(
        "fixture",
        "cat = { d = { targets = { BBB CCC } cost = 10 } }",
    ));
    w.politics.political_power[0] = 100_00;
    let snap = Snapshot { targeted_offers: aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0), ..Default::default() };
    let expected = ("cat".into(), "d".into(), TargetId::Country(2));
    assert_eq!(launch_action("targeted_launch_1", &snap), Some(Ok(expected.clone())));
    assert_eq!(launch_action("targeted_launch_1_bg", &snap), Some(Ok(expected.clone())));
    assert_eq!(launch_action("targeted_complete_1", &snap), None);
    assert_eq!(launch_action("targeted_launch_999", &snap), Some(Err("ENGINE_TARGETED_REJECTED")));
    let (category, decision, target) = expected;
    let command = Command::Country(crate::sim::CountryCommand::TakeTargetedDecision { owner: CountryId(0), category, decision, target });
    assert_eq!(crate::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command), Some((0, TargetedFeedback::Started(10))));
    assert_eq!(crate::sim::targeted_decision_frontend::apply_targeted_command(&mut w, &command), Some((0, TargetedFeedback::Rejected)));
    assert_eq!(w.politics.political_power[0], 90_00);
    let retained =
        aoww_core::sim::targeted_runtime_state::targeted_runtime_instance(&w, CountryId(0), "cat", "d", TargetId::Country(2)).unwrap();
    assert_eq!(
        (retained.state, retained.timer),
        (1, Some(1)),
        "zero days_remove becomes one retained active update, not an immediate cooldown"
    );
    let fresh = Snapshot { targeted_offers: aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, 0), ..Default::default() };
    assert_eq!(launch_action("targeted_launch_1", &fresh), Some(Err("ENGINE_TARGETED_ACTIVE")));
    for language in ["l_english", "l_simp_chinese"] {
        let loc = crate::assets::loc::Loc { language: language.into(), entries: Default::default() };
        for feedback in [
            TargetedFeedback::Started(10),
            TargetedFeedback::Completed,
            TargetedFeedback::Rejected,
            TargetedFeedback::Unknown,
            TargetedFeedback::PartiallyApplied,
        ] {
            assert!(!feedback_text(&loc, &feedback).contains("ENGINE_"));
        }
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data")]
fn targeted_launch_real_state_choices_draw_and_export_desktop_fixture() {
    let Some((mut w, data)) = crate::testkit::real_world(WarMode::None) else {
        return;
    };
    let actor = data.tag("AUS").unwrap();
    let dir = crate::testkit::game_dir().unwrap();
    w.session.human_country = Some(actor);
    w.politics.political_power[actor as usize] = 100_00;
    w.script_vars.flags[actor as usize].insert("AUS_antischluss_active_flag".into());
    aoww_core::sim::world_day::set_peace_conference(&mut w, true);
    let all = aoww_core::sim::targeted_decision_frontend::targeted_offers(&mut w, actor);
    let offers: Vec<_> = all.into_iter().filter(|o| o.decision == "AUS_state_garrison").collect();
    assert!(offers.len() >= 2 && offers.iter().all(|o| o.target.is_some()), "{offers:?}");
    assert!(offers.iter().all(|o| o.verdict == crate::targeted_decision_runtime::TargetedVerdict::Allowed), "{offers:?}");
    for offer in &offers {
        let weight = aoww_core::sim::targeted_decision_ai::targeted_ai_weight(
            &mut w,
            actor,
            &offer.category,
            &offer.decision,
            offer.target.unwrap(),
        );
        eprintln!("real AUS state-target ai_will_do {:?}: {weight:?}", offer.target);
        assert!(matches!(weight, crate::sim::TargetedAiWeight::Weight(v) if v > 0.0));
    }
    let mut snap = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(actor));
    snap.decisions.clear();
    snap.selectable_missions.clear();
    snap.targeted_offers = offers;
    let windows = crate::assets::gui::load_all(&dir);
    for (language, width, height) in [("english", 1280, 720), ("simp_chinese", 1920, 1080)] {
        let loc = crate::assets::loc::Loc::load(&dir, language);
        let mut ui = Ui::new(&dir, crate::assets::gfx::load(&dir), loc);
        hide_unsupported(&mut ui);
        let mut canvas = Image::new(width, height);
        for px in canvas.rgba.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[30, 30, 30, 255]);
        }
        prepare(&mut ui);
        ui.draw_element(&mut canvas, &windows[PANEL], Rect { x: 0.0, y: 0.0, w: width as f32, h: height as f32 });
        draw(&mut ui, &mut canvas, &windows, &snap, &w.st.decision_data, &DecisionUi::default());
        assert!(ui.hits.iter().any(|h| h.name == "targeted_launch_0"));
        assert!(ui.hits.iter().any(|h| h.name == "targeted_launch_1"));
        assert!(ui.text_overrides.values().any(|v| v.contains("25") && v.contains("30") && !v.contains("ENGINE_")));
        if let Some(out) = std::env::var_os("AOWW_TARGETED_QA") {
            std::fs::create_dir_all(&out).unwrap();
            let path = std::path::Path::new(&out).join(format!("targeted-launch-{language}.png"));
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
        }
    }
    if let Some(out) = std::env::var_os("AOWW_TARGETED_QA") {
        let out = std::path::PathBuf::from(out);
        aoww_core::sim::save_state::save_to(&w, &out.join("targeted-launch-fixture.aoww")).unwrap();
        w.politics.political_power[actor as usize] = 24_99;
        aoww_core::sim::save_state::save_to(&w, &out.join("targeted-no-power-fixture.aoww")).unwrap();
    }
}
