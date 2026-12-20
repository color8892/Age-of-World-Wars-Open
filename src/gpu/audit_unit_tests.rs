use super::*;

fn contains_named_element(element: &Element, name: &str) -> bool {
    element.name == name || element.children.iter().any(|child| contains_named_element(child, name))
}

fn contains_online_element(element: &Element) -> bool {
    element.external_link
        || ["social_", "pdx_online_", "online_account"].iter().any(|prefix| element.name.starts_with(prefix))
        || element.children.iter().any(contains_online_element)
}

/// Nothing may be drawn without a handler unless `DEAD_REASONS` explains
/// why not: wire it, hide it, or record it there.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn every_drawn_control_has_a_handler_or_is_known() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let mut unexpected = Vec::new();
    for (window, controls) in inventory(&ui, &windows) {
        for (name, status) in controls {
            if status == Status::Dead && reason(&name).is_none() {
                unexpected.push(format!("{window}/{name}"));
            }
        }
    }
    assert!(
        unexpected.is_empty(),
        "{} control(s) are drawn but nothing handles them; wire them, hide them, or add them to DEAD_REASONS:\n{}",
        unexpected.len(),
        unexpected.join("\n")
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn a_hide_never_removes_a_wired_control_from_another_window() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let conflicts = conflicts(&ui, &windows);
    assert!(conflicts.is_empty(), "handled but hidden by name: {conflicts:?}");
}

/// A window name that does not exist would silently drop out of the audit,
/// so the list has to keep up with the panel constants.
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn every_audited_window_exists() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (_, windows) = super::super::new_ui(&dir, "simp_chinese");
    let missing: Vec<_> = audited_windows().into_iter().filter(|n| !windows.contains_key(*n)).collect();
    assert!(missing.is_empty(), "audited windows that the game data does not have: {missing:?}");
}

#[test]
fn every_topbar_panel_is_audited() {
    let audited = audited_windows();
    for &(button, panel) in super::super::PANEL_BUTTONS {
        assert!(audited.contains(&panel), "{button} opens unaudited panel {panel}");
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn online_and_platform_entry_points_are_removed_from_single_player_ui() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let lobby_and_multiplayer = [
        "reopen_ingame_lobby_container",
        "reopen_ingame_lobby",
        "reopen_ingame_lobby_label",
        "handle_pinged",
        "offensive_ping",
        "defensive_ping",
        "wiki_link_1",
        "youtube_tutorial_link",
    ];
    for name in frontend::REMOVE_ONLINE_ELEMENTS
        .iter()
        .copied()
        .chain(settings_ui::ONLINE_CONTROLS.iter().copied())
        .chain(settings_ui::ONLINE_LABELS.iter().copied())
        .chain(settings_ui::CHAT_ONLY.iter().copied())
        .chain(lobby_and_multiplayer.iter().copied())
    {
        assert!(
            windows.values().all(|root| !contains_named_element(root, name)),
            "online/platform element {name} must be absent from the runtime UI tree"
        );
        assert!(!ui.hidden.contains(name), "removed element {name} should not rely on hidden state");
    }
    assert!(windows.values().all(|root| !contains_online_element(root)), "online/social UI or external links remain in the runtime tree");
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn intelligence_faction_button_reports_its_panel_action() {
    let Some(dir) = crate::testkit::game_dir() else { return };
    let (ui, windows) = super::super::new_ui(&dir, "simp_chinese");
    let panel = windows.get("countryintelligenceagencyview").expect("intelligence window");
    let controls = window_controls("countryintelligenceagencyview", panel, &ui);
    assert!(controls.contains(&("faction_button".into(), Status::Notice)));
    assert!(controls.contains(&("creation_button".into(), Status::Wired)), "agency creation now reaches the simulation command");
}

/// Run explicitly after changing UI handlers to refresh the checked-in
/// inventory when the ordinary executable is unavailable on this host.
#[test]
#[ignore = "writes docs/ui-controls.md"]
fn regenerate_ui_controls_report() {
    let dir = crate::testkit::game_dir().expect("copied game data");
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/ui-controls.md");
    write_report(&dir, "simp_chinese", &out).expect("write UI control inventory");
}

#[test]
fn control_report_names_the_layout_actually_inspected() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("content/own");
    let loc = crate::assets::loc::Loc::load_with_overlay(&root, "english", None);
    let mut ui = Ui::new(&root, Default::default(), loc);
    let windows = HashMap::new();
    for (own, name) in [(true, "own"), (false, "original")] {
        ui.set_own_root(own);
        let report = markdown(&ui, &windows);
        assert!(report.contains(&format!("--ui {name}`")));
        assert!(report.contains("\n\nWired "));
        assert!(!report.contains(r"\n"));
    }
}
