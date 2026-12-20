use super::*;
use crate::sim::CountryId;
#[test]
fn naval_sea_refuel_gui_query_cpu_render_are_readonly_and_ports_are_explicit() {
    let (w, fleet, _, port, _) = crate::testkit::sea_refuel_world();
    let before = crate::testkit::world_bytes(&w);
    let panel = crate::query::client::sea_refuel_panel(&crate::query::RULES, &w, 0, fleet, None, 0).unwrap();
    let mut state = SeaRefuelUi::open(&panel);
    assert_eq!(state.port, None);
    assert!(panel.quote.is_none());
    assert!(state.click(&panel, "searf_launch", false, 6).is_err());
    assert!(state.click(&panel, "searf_port_4294967295", false, 6).is_err());
    assert_eq!(state.port, None);
    let mut seen = std::collections::BTreeSet::new();
    let dir = crate::testkit::game_dir().expect("native fonts required");
    let mut ui = crate::assets::ui::Ui::new(
        &dir,
        crate::assets::gfx::load(&dir),
        crate::assets::loc::Loc { language: "english".into(), entries: Default::default() },
    );
    assert!(ui.font("hoi_16mbs").is_some(), "real toolbar font must render");
    for _ in 0..64 {
        let rows = state.rows(&panel, false, 6);
        let mut canvas = crate::assets::image::Image::new(640, 360);
        ui.clear_controls();
        super::super::draw_toolbar_list_width(
            &mut ui,
            &mut canvas,
            crate::assets::ui::Rect { x: 600.0, y: 20.0, w: 20.0, h: 20.0 },
            "海上補油",
            &rows,
            520.0,
        );
        assert!(!ui.labels.is_empty());
        assert!(canvas.rgba.iter().any(|&b| b != 0));
        for h in &ui.hits {
            assert!(super::super::audit::wired(&h.name), "{}", h.name);
            assert!(h.rect.x >= 0.0 && h.rect.y >= 0.0 && h.rect.x + h.rect.w <= 640.0 && h.rect.y + h.rect.h <= 360.0);
            seen.insert(h.name.clone());
        }
        let old = state.page;
        state.click(&panel, "searf_next", false, 6).unwrap();
        if state.page == old {
            break;
        }
    }
    for p in &panel.ports {
        assert!(seen.contains(&format!("searf_port_{}", p.province)), "every authoritative port is reachable through pages");
    }
    state.click(&panel, &format!("searf_port_{port}"), false, 6).unwrap();
    assert_eq!(state.port, Some(port));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert!(crate::query::client::sea_refuel_panel(&crate::query::RULES, &w, 1, fleet, None, 10).is_err());
}
#[test]
fn naval_sea_refuel_gui_confirm_queue_runtime_receipt_and_rejections_are_real() {
    let (mut w, fleet, _, port, _) = crate::testkit::sea_refuel_world();
    let panel = crate::query::client::sea_refuel_panel(&crate::query::RULES, &w, 0, fleet, None, 0).unwrap();
    let mut state = SeaRefuelUi::open(&panel);
    state.fuel = 10;
    state.click(&panel, &format!("searf_port_{port}"), false, 8).unwrap();
    let panel = crate::query::client::sea_refuel_panel(&crate::query::RULES, &w, 0, fleet, state.port, state.fuel).unwrap();
    assert!(panel.quote.is_some());
    assert!(state.click(&panel, "searf_launch", false, 8).is_err());
    state.click(&panel, "searf_review", false, 8).unwrap();
    let mut changed = panel.clone();
    changed.quote.as_mut().unwrap().convoys += 1;
    assert!(state.click(&changed, "searf_launch", false, 8).is_err(), "cost changes require fresh confirmation");
    state.click(&panel, "searf_review", false, 8).unwrap();
    let action = state.click(&panel, "searf_launch", false, 8).unwrap().unwrap();
    let mut queue = super::super::player_actions::PlayerActions::default();
    queue.enqueue(action);
    let request = queue.next(0).unwrap();
    let mut runtime = crate::player::Runtime::default();
    let before = crate::testkit::world_bytes(&w);
    let mut stale = request.clone();
    stale.command_id = "gui-refuel-wrong-cost".into();
    let Action::FleetRefuel { expected: Some(ref mut q), .. } = stale.action else {
        panic!("GUI must carry the authoritative quote into the real runner command");
    };
    q.convoys += 1;
    assert!(runtime.execute(&mut w, 0, &stale).unwrap_err().contains("quote changed"));
    assert_eq!(crate::testkit::world_bytes(&w), before);
    assert_eq!(runtime.revision, 0);
    let receipt = runtime.execute(&mut w, 0, &request).unwrap();
    let (send, reply) = std::sync::mpsc::channel();
    queue.pending = Some(reply);
    send.send(Ok(receipt.clone())).unwrap();
    assert_eq!(queue.poll(runtime.revision).unwrap().unwrap(), receipt);
    assert!(!queue.busy());
    let after = crate::testkit::world_bytes(&w);
    assert_eq!(runtime.execute(&mut w, 0, &request).unwrap(), receipt);
    assert_eq!(crate::testkit::world_bytes(&w), after);
    let panel = crate::query::client::sea_refuel_panel(&crate::query::RULES, &w, 0, fleet, state.port, state.fuel).unwrap();
    assert!(panel.refusal.as_ref().unwrap().contains("already"));
    assert!(state.click(&panel, "searf_review", false, 8).is_err());
    assert_eq!(crate::testkit::world_bytes(&w), after);
    let id = panel.voyages[0].id;
    let action = state.click(&panel, &format!("searf_cancel_{id}"), false, 8).unwrap().unwrap();
    queue.enqueue(action);
    let request = queue.next(runtime.revision).unwrap();
    runtime.execute(&mut w, 0, &request).unwrap();
    assert!(crate::sim::sea_refuel::sea_refuel_voyages(&w, CountryId(0))[0].returning);
    assert_eq!(crate::sim::sea_refuel::sea_refuel_voyages(&w, CountryId(0))[0].returned_micro, 0);
    let file = crate::testkit::TempSave::new("gui-refuel");
    crate::sim::save_state::save_to(&w, &file).unwrap();
    let raw = crate::save::read(&file).unwrap();
    let mut loaded = w.clone();
    crate::testkit::load_complete(&mut loaded, raw).expect("complete current Header reader");
    assert_eq!(crate::testkit::world_bytes(&w), crate::testkit::world_bytes(&loaded));
}
