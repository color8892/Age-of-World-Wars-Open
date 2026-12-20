use super::*;
use crate::sim::CountryId;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires original event UI/localization/fonts")]
fn operative_event_gui_native_six_notifications_render_bilingually_without_world_reads() {
    let dir = crate::testkit::game_dir().expect("native event UI requires actual game data");
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native event UI requires actual world");
    let owner = w.st.tag_lookup["ENG"];
    let captor = w.st.tag_lookup["GER"];
    for country in [owner, captor] {
        w.people.agency[country as usize] = Some(crate::sim::Agency { created: true, ..Default::default() });
    }
    w.session.human_country = Some(captor);
    let (root, _) = crate::pdx::parse(
        "create_operative_leader = { name = Alice gender = female traits = { operative_tough } bypass_recruitment = yes }",
    );
    aoww_core::script::effect_dispatch::run_effects(&mut w, &crate::pdx::Script::from_block(&root, &Default::default()), owner);
    assert!(aoww_core::sim::operative_events::operative_event_test_capture(&mut w, CountryId(owner), 0, captor));
    aoww_core::sim::operative_events::operative_event_test_settle(&mut w, 24);
    let snapshot = crate::query::take_snapshot_for(&crate::query::RULES, &w, Some(captor));
    assert_eq!(snapshot.operative_event.as_ref().unwrap().event_id, "lar_operative_event.6");
    let before = crate::testkit::world_bytes(&w);
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, windows) = super::super::new_ui(&dir, language);
        for number in 1..=6 {
            let id = format!("lar_operative_event.{number}");
            let definition =
                &data.operative_events.events[*data.operative_events.index.get(&id).expect("all six public native notifications") as usize];
            let mut scene = snapshot.clone();
            let event = scene.operative_event.as_mut().unwrap();
            event.event_id = definition.id.clone();
            event.title = definition.title.clone();
            event.desc = definition.desc.clone();
            event.from_from_country = Some(if definition.id == "lar_operative_event.5" { owner } else { captor });
            event.choices = definition
                .options
                .iter()
                .enumerate()
                .map(|(i, o)| crate::view::operative_events::OperativeEventChoiceView { index: i as u16, name: o.name.clone() })
                .collect();
            let description = operative_text(&ui, data, event, &event.desc);
            assert!(description.contains("Alice"));
            assert!(!description.contains("[This."));
            assert!(!description.contains("[From."));
            if language == "simp_chinese" {
                assert!(!description.contains(" she "));
            }
            let mut canvas = Image::new(width, height);
            draw(&mut ui, &mut canvas, &windows, &scene, &data.events, data, captor, 0);
            assert!(ui.hits.iter().any(|h| h.name == "operative_event_option_0"));
            assert!(!ui.hits.iter().any(|h| h.name.starts_with("event_option_")));
            assert!(ui.hits.iter().all(|h| h.rect.x >= 0.0
                && h.rect.y >= 0.0
                && h.rect.x + h.rect.w <= width as f32
                && h.rect.y + h.rect.h <= height as f32));
            assert_eq!(operative_click("operative_event_option_0"), Some(0));
            assert_eq!(click("operative_event_option_0"), None);
            if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
                std::fs::create_dir_all(&out).unwrap();
                let path = std::path::Path::new(&out).join(format!("{}-{language}.png", definition.id));
                let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), width, height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
            }
        }
    }
    assert_eq!(crate::testkit::world_bytes(&w), before);
}
