use super::*;
use crate::query::economy_ui::mio_panel;

#[test]
fn mio_line_assignment_gui_uses_real_line_owned_tokens_and_transactional_detach() {
    let mut w = crate::testkit::mio_management_world();
    let line = 900;
    w.production.production_lines[0].push(crate::sim::ProductionLine {
        id: line,
        equipment_type: crate::sim::EquipmentType::InfantryWeapons,
        ..Default::default()
    });
    let mut state = MioUi { assignment_line: Some(line), ..Default::default() };
    let p = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &w, 0, None, Some(line));
    assert!(click(&mut state, &p, "mio_assign_foreign_mio").is_err());
    let request = click(&mut state, &p, "mio_assign_player_mio").unwrap().unwrap();
    let retry = click(&mut state, &p, "mio_assign_player_mio").unwrap().unwrap();
    assert_eq!(request.command_id, retry.command_id);
    let mut runtime = crate::player::Runtime::from_world(&w);
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    assert_eq!(runtime.execute(&mut w, 0, &retry).unwrap(), receipt);
    let m = aoww_core::sim::mio::mio_of(&w, aoww_types::CountryId(0), "player_mio").unwrap();
    assert!(w.production.mio.mios[m as usize].lines.contains(&line));
    let p = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &w, 0, None, Some(line));
    assert!(click(&mut state, &p, "mio_assign_player_mio").is_err());
    let request = click(&mut state, &p, "mio_assign_none").unwrap().unwrap();
    runtime.execute(&mut w, 0, &request).unwrap();
    assert!(!w.production.mio.mios[m as usize].lines.contains(&line));
    w.production.production_lines[0].retain(|l| l.id != line);
    let p = crate::query::economy_ui::mio_line_panel(&crate::query::RULES, &w, 0, None, Some(line));
    assert!(p.assignments.iter().all(|a| a.blocked.is_some()));
}

fn shot(canvas: &Image, name: &str, language: &str) {
    if let Ok(out) = std::env::var("AOWW_SHOT_DIR") {
        let file = std::fs::File::create(std::path::Path::new(&out).join(format!("mio-{name}-{language}.png"))).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), canvas.width, canvas.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&canvas.rgba).unwrap();
    }
}

#[test]
fn mio_management_gui_clicks_use_tokens_revision_and_exact_retry() {
    let mut w = crate::testkit::mio_management_world();
    let mut state = MioUi::default();
    let panel = mio_panel(&crate::query::RULES, &w, 0, None);
    click(&mut state, &panel, "mio_detail_trait_child").unwrap();
    assert_eq!(state.detail, Some((false, "child".into())));
    click(&mut state, &panel, "mio_detail_back").unwrap();
    assert!(state.detail.is_none());
    assert!(click(&mut state, &panel, "mio_trait_child").is_err());
    let request = click(&mut state, &panel, "mio_trait_root").unwrap().unwrap();
    let retry = click(&mut state, &panel, "mio_trait_root").unwrap().unwrap();
    assert_eq!(request.command_id, retry.command_id);
    assert!(request.command_id.len() < 96);
    let mut runtime = crate::player::Runtime::from_world(&w);
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    crate::testkit::assert_world_unchanged!(w, assert_eq!(runtime.execute(&mut w, 0, &retry).unwrap(), receipt));
    let panel = mio_panel(&crate::query::RULES, &w, 0, None);
    click(&mut state, &panel, "mio_policies").unwrap();
    let request = click(&mut state, &panel, "mio_policy_first").unwrap().unwrap();
    assert_eq!(request.player_revision, 1);
    assert!(
        matches!(&request.action, Action::MioPolicy { organization, policy } if organization == "player_mio" && policy.as_deref() == Some("first"))
    );
    runtime.execute(&mut w, 0, &request).unwrap();
    assert_eq!(w.politics.political_power[0], 4000);
    let stale = click(&mut state, &panel, "mio_policy_second").unwrap().unwrap();
    assert!(runtime.execute(&mut w, 0, &stale).is_err());
    let panel = mio_panel(&crate::query::RULES, &w, 0, None);
    assert!(click(&mut state, &panel, "mio_policy_none").is_err());
    assert!(click(&mut state, &panel, "mio_org_foreign_mio").is_err());
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game UI assets")]
fn mio_management_gui_renders_bilingual_pages_and_disables_blocked_actions() {
    let Some(dir) = crate::testkit::game_dir() else {
        return;
    };
    let w = crate::testkit::mio_management_world();
    for (language, width, height) in [("english", 1280, 800), ("simp_chinese", 1920, 1080)] {
        let (mut ui, _) = super::super::new_ui(&dir, language);
        for (name, policies) in [("traits", false), ("policies", true)] {
            let state = MioUi { policies, ..Default::default() };
            let mut panel = mio_panel(&crate::query::RULES, &w, 0, None);
            let mut canvas = Image::new(width, height);
            ui.hits.push(Hit { name: "underlying_production".into(), rect: Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 } });
            draw(&mut ui, &mut canvas, &state, &panel);
            assert!(ui.hits.iter().all(|h| h.name != "underlying_production"));
            assert!(ui.hits.iter().any(|h| h.name == "mio_close"));
            assert!(ui.hits.iter().any(|h| h.name == if policies { "mio_policy_first" } else { "mio_trait_root" }));
            assert!(!ui.hits.iter().any(|h| {
                ["mio_trait_child", "mio_trait_hidden", "mio_policy_hidden", "mio_policy_blocked"].contains(&h.name.as_str())
            }));
            assert!(!ui.labels.is_empty());
            assert!(ui.hits.iter().any(|h| h.name.starts_with("mio_detail_")));
            assert!(ui.labels.iter().all(|(s, _)| !s.contains("ENGINE_MIO_REMOVE")));
            for h in &ui.hits {
                assert!(h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= width as f32 && h.rect.y + h.rect.h <= height as f32);
            }
            shot(&canvas, name, language);
            // Large lists/details keep every choice reachable and the underlying panel blocked.
            let organization = panel.organizations[0].clone();
            for n in 1..10 {
                let mut r = organization.clone();
                r.summary.token = format!("page_org_{n}");
                panel.organizations.push(r);
            }
            let mut paging = MioUi { policies, organization_page: 1, ..Default::default() };
            draw(&mut ui, &mut canvas, &paging, &panel);
            assert!(ui.hits.iter().any(|h| h.name == "mio_org_page_org_7"));
            assert!(ui.hits.iter().any(|h| h.name == "mio_org_prev"));
            let token = if policies { "first" } else { "root" };
            click(&mut paging, &panel, &format!("mio_detail_{}_{token}", if policies { "policy" } else { "trait" })).unwrap();
            let many: Vec<_> = (0..30).map(|n| (format!("detail_bonus_{n}"), 0.1)).collect();
            if policies {
                panel.policies[1].organization_modifier = many;
            } else {
                panel.traits[0].organization_modifier = many;
            }
            draw(&mut ui, &mut canvas, &paging, &panel);
            assert!(ui.hits.iter().any(|h| h.name == "mio_detail_next"));
            shot(&canvas, &format!("detail-{name}"), language);
            click(&mut paging, &panel, "mio_detail_next").unwrap();
            draw(&mut ui, &mut canvas, &paging, &panel);
            assert!(ui.hits.iter().any(|h| h.name == "mio_detail_prev"));
        }
    }
}
