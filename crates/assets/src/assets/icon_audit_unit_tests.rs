use super::*;
#[test]
fn distinct_references_include_background_and_nested_fonts() {
    let mut root = Element { sprite: Some("GFX_same".into()), background: Some("GFX_bg".into()), ..Default::default() };
    root.children.push(Element { sprite: Some("GFX_same".into()), font: Some("font_a".into()), ..Default::default() });
    let (mut sprites, mut fonts, mut count) = (BTreeSet::new(), BTreeSet::new(), 0);
    references(&root, &mut sprites, &mut fonts, &mut count);
    assert_eq!(sprites.len(), 2);
    assert_eq!(fonts.len(), 1);
    assert_eq!(count, 2);
}

#[test]
fn explicit_bad_frames_are_separate_from_legal_hover_clamp_and_unknown_geometry() {
    let mut root = Element { name: "root".into(), ..Default::default() };
    root.children.push(Element { name: "explicit".into(), sprite: Some("GFX_one".into()), frame: 3, ..Default::default() });
    root.children.push(Element {
        name: "hover".into(),
        kind: "buttontype".into(),
        sprite: Some("GFX_one".into()),
        frame: 1,
        scale: 1.0,
        ..Default::default()
    });
    root.children.push(Element { name: "unknown".into(), sprite: Some("GFX_unknown".into()), frame: 1, scale: 1.0, ..Default::default() });
    let metadata = BTreeMap::from([("GFX_one".into(), (1, false, 16, 16)), ("GFX_unknown".into(), (1, true, 64, 64))]);
    let (mut clamps, mut geometry) = (Vec::new(), Vec::new());
    frame_geometry_diagnostics(&root, "", &metadata, &mut clamps, &mut geometry);
    assert_eq!(clamps.iter().filter(|v| v["classification"] == "explicit_frame_out_of_range").count(), 1);
    assert_eq!(clamps.iter().filter(|v| v["classification"] == "legal_hover_clamp_candidate").count(), 1);
    assert!(geometry.iter().any(|v| v["sprite"] == "GFX_unknown"));
    assert!(clamps.iter().filter(|v| v["classification"] == "legal_hover_clamp_candidate").all(|v| v["rendered_in_baseline"] == false));
}

#[test]
fn art_audit_uses_the_selected_layout_even_when_the_pack_has_no_interface() {
    // Layout selection is process-wide. Keep other tests on their original source.
    const CHILD: &str = "AOWW_ART_AUDIT_TEST_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("own") {
        let name = "assets::icon_audit::tests::art_audit_uses_the_selected_layout_even_when_the_pack_has_no_interface";
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1", "--nocapture"])
            .env(CHILD, "own")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&run.stdout);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success() && stdout.contains("1 passed"), "{stdout} {stderr}");
        return;
    }

    use crate::assets::ui_source::{self, UiSource};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let layout = root.join("ui");
    let dir = std::env::temp_dir().join(format!("aoww-layout-audit-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let report = dir.join("audit.json");
    ui_source::select(UiSource::Own, layout.clone());
    let english = Loc::load_for_ui(&dir, "english");
    let chinese = Loc::load_for_ui(&dir, "simp_chinese");
    let result = write_report(&dir, "english", ArtMode::Original, &root.join("art"), (320, 180), &report);
    let bytes = std::fs::read(&report);
    if bytes.is_ok() {
        std::fs::remove_file(&report).unwrap();
    }
    std::fs::remove_dir(&dir).unwrap();
    result.unwrap();
    assert_eq!(english.resolve("M3_ST_TITLE"), "Settings");
    assert_eq!(chinese.resolve("M3_ST_TITLE"), "设置");
    let doc: serde_json::Value = serde_json::from_slice(&bytes.unwrap()).unwrap();
    assert_eq!(doc["ui_source"], "own");
    assert_eq!(doc["window_count"], gui::load_all(&layout).len());
    assert!(doc["windows"]["menu_settings_ingame"].is_object());
}
