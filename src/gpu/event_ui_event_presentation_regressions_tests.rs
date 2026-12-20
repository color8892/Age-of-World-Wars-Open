use super::*;
use crate::sim::CountryId;
use crate::testkit::script;
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native operative event assets required")]
fn actual_operative_delivery_renders_and_dispatches_existing_choice() {
    let dir = crate::testkit::game_dir().expect("native assets required");
    let (mut w, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native world required");
    let owner = w.st.tag_lookup["ENG"];
    let captor = w.st.tag_lookup["GER"];
    for c in [owner, captor] {
        w.people.agency[c as usize] = Some(crate::sim::Agency { created: true, ..Default::default() });
    }
    w.session.human_country = Some(captor);
    aoww_core::script::effect_dispatch::run_effects(
        &mut w,
        &script("create_operative_leader = { name = Alice gender = female traits = { operative_tough } bypass_recruitment = yes }"),
        owner,
    );
    assert!(aoww_core::sim::operative_events::operative_event_test_capture(&mut w, CountryId(owner), 0, captor));
    aoww_core::sim::operative_events::operative_event_test_settle(&mut w, 24);
    let snap = super::super::shot_snapshot(&w, captor);
    let event = snap.operative_event.as_ref().expect("real event producer");
    let choice = event.choices.first().expect("real legal option").index;
    let bytes = crate::testkit::world_bytes(&w);
    let (mut ui, windows) = super::super::new_ui(&dir, "english");
    let mut canvas = Image::new(640, 360);
    draw(&mut ui, &mut canvas, &windows, &snap, &data.events, data, captor, 0);
    assert!(ui.hits.iter().any(|h| operative_click(&h.name) == Some(choice)));
    assert_eq!(bytes, crate::testkit::world_bytes(&w));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut w,
        &[crate::sim::Command::Intelligence(crate::sim::IntelligenceCommand::OperativeEventChoice {
            owner: CountryId(captor),
            dispatch_id: event.dispatch_id,
            option: choice,
        })],
    );
    assert_ne!(crate::testkit::world_bytes(&w), bytes, "authoritative choice must consume the event");
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "native event layout and font assets required")]
fn actual_script_event_preview_pages_and_choice_keep_world_readonly() {
    let dir = crate::testkit::game_dir().expect("native event data required");
    let (mut world, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("native world required");
    let ger = data.tag("GER").unwrap();
    let pol = data.tag("POL").unwrap();
    let defs = std::sync::Arc::make_mut(&mut std::sync::Arc::make_mut(&mut world.st).events);
    let id = defs.events.len() as u32;
    let mut event = defs.events[0].clone();
    event.id = "test.render_scope".into();
    event.trigger = None;
    event.immediate = None;
    event.after = None;
    event.news = false;
    event.hidden = false;
    event.triggered_only = true;
    event.fire_only_once = false;
    event.title = "Presentation fixture".into();
    event.desc = (0..30).map(|n| format!("description line {n} with source context ")).collect::<String>();
    event.options = vec![
        crate::events::EventOption {
            name: "blocked".into(),
            ai_chance: None,
            trigger: Some(script("always = no")),
            effects: script("set_country_flag=wrong"),
        },
        crate::events::EventOption {
            name: "allowed".into(),
            ai_chance: None,
            trigger: Some(script("FROM = { tag = POL }")),
            effects: script("set_country_flag=accepted"),
        },
    ];
    for n in 2..=6 {
        event.options.push(crate::events::EventOption {
            name: if n <= 2 {
                format!("choice {n}")
            } else if n == 6 {
                (0..20).map(|i| format!("choice {n} line {i}\n")).collect()
            } else {
                format!("choice {n}\nsecond line\nthird line\nfourth line")
            },
            ai_chance: None,
            trigger: Some(script("FROM = { tag = POL }")),
            effects: script("set_country_flag=accepted"),
        });
    }
    defs.insert(event.id.clone(), id);
    defs.events.push(event);
    let mut events = (*world.st.events).clone();
    world.session.human_country = Some(ger);
    world.focus.manual[ger as usize] = true;
    aoww_core::script::effect_dispatch::run_effects(
        &mut world,
        &script("GER = { country_event = { id = test.render_scope days = 0 } }"),
        pol,
    );
    aoww_core::sim::world_day::step_day(&mut world);
    let bytes = crate::testkit::world_bytes(&world);
    let checksum = aoww_core::sim::world_day::checksum(&world);
    let snapshot = super::super::shot_snapshot(&world, ger);
    assert_eq!(snapshot.player_event, Some((id, pol)));
    assert_eq!(snapshot.player_event_choices, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(bytes, crate::testkit::world_bytes(&world));
    assert_eq!(checksum, aoww_core::sim::world_day::checksum(&world));
    for news in [false, true] {
        events.events[id as usize].news = news;
        for language in ["english", "simp_chinese"] {
            let (mut ui, windows) = super::super::new_ui(&dir, language);
            let (_, desc, choices, _, _) = event_content(&ui, &snapshot, &events, data, ger).unwrap();
            let win = windows.get(if news { "EventWindow_News" } else { "EventWindow" }).unwrap();
            let entry = windows.get("event_option_entry").unwrap();
            let parts = event_geometry(&mut ui, win, &desc, &choices, entry).unwrap().8;
            assert_eq!(parts[0][0].index, 0);
            assert_eq!(parts[0][1].index, 1);
            assert!(parts.iter().all(|page| page.len() <= 4));
            let long: Vec<_> = parts.iter().flatten().filter(|part| choices[part.index].0 == 6).collect();
            assert!(long.len() > 1);
            assert_eq!(long[0].first, 0);
            for pair in long.windows(2) {
                assert_eq!(pair[0].first + pair[0].count, pair[1].first);
            }
            assert!(choices.iter().enumerate().all(|(i, _)| parts.iter().flatten().any(|p| p.index == i)));
            for mode in [crate::assets::art::ArtMode::Original, crate::assets::art::ArtMode::Pack, crate::assets::art::ArtMode::Placeholder]
            {
                ui.configure_art(mode, std::path::Path::new("art")).expect("selected art metadata required");
                let pages = page_count(&mut ui, &windows, &snapshot, &events, data, ger);
                assert!(pages > 1);
                for (width, height) in [(640, 360), (1280, 800), (1920, 1080)] {
                    for scale in [0.8, 1.0, 1.25] {
                        for page in 0..pages {
                            let viewport = super::super::ui_scale::Viewport::new((width, height), scale);
                            let mut canvas = Image::new(viewport.logical.0, viewport.logical.1);
                            draw(&mut ui, &mut canvas, &windows, &snapshot, &events, data, ger, page);
                            assert!(canvas.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
                            let hits: Vec<_> = ui.hits.iter().filter(|h| h.name.starts_with("event_option_")).collect();
                            assert!(!hits.is_empty());
                            for (i, hit) in hits.iter().enumerate() {
                                assert_ne!(hit.name, "event_option_0");
                                assert!(
                                    hit.rect.x >= 0.0
                                        && hit.rect.y >= 0.0
                                        && hit.rect.x + hit.rect.w <= viewport.logical.0 as f32
                                        && hit.rect.y + hit.rect.h <= viewport.logical.1 as f32
                                );
                                let physical = viewport.physical_rect([hit.rect.x, hit.rect.y, hit.rect.w, hit.rect.h]);
                                assert!(
                                    physical[0] >= 0.0
                                        && physical[1] >= 0.0
                                        && physical[0] + physical[2] <= width as f32 + 0.01
                                        && physical[1] + physical[3] <= height as f32 + 0.01
                                );
                                for other in hits.iter().skip(i + 1) {
                                    assert!(
                                        hit.rect.y + hit.rect.h <= other.rect.y + 0.01 || other.rect.y + other.rect.h <= hit.rect.y + 0.01
                                    );
                                }
                            }
                            if page == 0 {
                                assert!(hits.iter().any(|h| h.name == "event_option_1"));
                                assert!(hits.iter().any(|h| h.name == "event_option_2"));
                            }
                            assert!(ui.labels.iter().any(|(s, _)| s.contains("description line")));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(bytes, crate::testkit::world_bytes(&world));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 0 })],
    );
    assert_eq!(aoww_core::script::conditions::trigger(&world, &script("has_country_flag=wrong"), ger), Some(false));
    let _ = aoww_core::sim::world_commands::apply_commands(
        &mut world,
        &[crate::sim::Command::Country(crate::sim::CountryCommand::EventChoice { owner: CountryId(ger), option: 1 })],
    );
    assert_eq!(aoww_core::script::conditions::trigger(&world, &script("has_country_flag=accepted"), ger), Some(true));
}
