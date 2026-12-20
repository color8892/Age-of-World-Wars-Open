use super::*;
fn isolated(name: &str) -> bool {
    const MARKER: &str = "AOWW_SHOT_BATCH_TEST_WORKER";
    if std::env::var(MARKER).as_deref() == Ok(name) {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(MARKER, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success() && stdout.contains("1 passed"), "isolated {name}: {stdout} {stderr}");
    false
}
#[test]
fn parser_requires_named_fields_and_rejects_unknown() {
    assert!(parse(r#"{"cases":[{"country":"GER","art":"original","panel":"settings","out":"a.png"}]}"#).is_ok());
    assert!(parse(r#"{"cases":[]}"#).is_err());
    assert!(parse(r#"{"cases":[{"country":"GER","art":"original","panel":"x","out":"a","extra":1}]}"#).is_err());
}
#[test]
fn strict_panel_selector_rejects_silent_fallbacks() {
    let data = crate::testkit::grid_data(12, 4, &["GER", "POL"], 1, 2);
    let world = crate::sim::new_world(std::sync::Arc::new(crate::testkit::grid_map(12, 4, 0)), &data, crate::sim::WarMode::None, 1.0);
    let windows = std::collections::HashMap::new();
    for panel in [
        "techtreeTypo",
        "state:bad",
        "state:4294967295",
        "template_models:bad",
        "template_models:0:bad",
        "template_models:0:0:0:extra",
        "template_lines:0:0:bad",
        "template_lines:0:0:0:extra",
        "tank_designer_typo",
        "tank_designer:nope",
        "tank_designer:0:slot:bad:extra",
        "cryptologyTypo",
        "cryptology:NO_SUCH_TAG",
        "cryptology:GER:extra",
    ] {
        assert!(gpu::validate_batch_panel(&world, &data, 0, panel, &windows).is_err(), "accepted {panel}");
    }
    assert_eq!(gpu::validate_batch_panel(&world, &data, 0, "settings", &windows).unwrap(), "settings");
}
#[test]
fn duplicate_destinations_are_refused() {
    let p = std::env::temp_dir();
    let c = Case {
        country: "GER".into(),
        art: "original".into(),
        panel: "settings".into(),
        out: p.join(format!("aoww-batch-{}.png", std::process::id())),
    };
    let d = Case { country: c.country.clone(), art: c.art.clone(), panel: c.panel.clone(), out: c.out.clone() };
    assert!(destinations(&[c, d], &p.join(format!("aoww-batch-{}.json", std::process::id())), &[]).is_err());
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires game data and offscreen GPU")]
fn case_scope_screenshot_matches_single_shot() {
    if !isolated("entry::headless_batch::tests::case_scope_screenshot_matches_single_shot") {
        return;
    }
    let (world, data) = crate::testkit::real_world(crate::sim::WarMode::None).expect("installed data");
    let game = crate::testkit::game_dir().unwrap();
    let player = data.tag("GER").unwrap();
    let root = std::env::temp_dir().join(format!("aoww-shot-batch-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let make = |name: &str| gpu::Shot {
        art_mode: assets::art::ArtMode::Placeholder,
        art_dir: default_art_dir(),
        at: (2900.0, 520.0, 700.0),
        size: (640, 360),
        mode: MapMode::Political,
        out: root.join(name),
        panel: Some("settings".into()),
        hour: 12.0,
        animation_time: Some(0.0),
    };
    gpu::screenshot(&game, "simp_chinese", &world, data, player, &make("single.png")).unwrap();
    let log = root.join("case.tsv");
    assets::usage_log::begin_case(&log).unwrap();
    let result = gpu::screenshot(&game, "simp_chinese", &world, data, player, &make("case.png"));
    let close = assets::usage_log::finish_case();
    result.unwrap();
    close.unwrap();
    let single = std::fs::read(root.join("single.png")).unwrap();
    let case = std::fs::read(root.join("case.png")).unwrap();
    assert!(single == case, "complete PNG bytes differ: single={} case={}", aoww_core::sha256_hex(&single), aoww_core::sha256_hex(&case));
    assert!(std::fs::metadata(&log).unwrap().len() > 0);
    for name in ["single.png", "case.png", "case.tsv"] {
        std::fs::remove_file(root.join(name)).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn failed_setup_writes_not_run_manifest() {
    let dir = std::env::temp_dir().join(format!("aoww-batch-setup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("cases.json");
    let manifest = dir.join("manifest.json");
    std::fs::write(
        &input,
        format!(
            r#"{{"cases":[{{"country":"GER","art":"original","panel":"settings","out":{:?}}}]}}"#,
            dir.join("case.png").to_string_lossy()
        ),
    )
    .unwrap();
    let args = parse_checkout_args(
        [
            "shot-batch".to_string(),
            "--script".into(),
            input.to_string_lossy().into_owned(),
            "--out".into(),
            manifest.to_string_lossy().into_owned(),
            "--load".into(),
            dir.join("absent.aoww").to_string_lossy().into_owned(),
        ]
        .into_iter(),
    )
    .unwrap();
    assert!(run(&args).is_err());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(v["status"], "SETUP_FAILED");
    assert_eq!(v["cases"][0]["status"], "NOT_RUN");
    std::fs::remove_file(input).unwrap();
    std::fs::remove_file(manifest).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires game data and offscreen GPU")]
fn failed_case_does_not_block_later_independent_logs() {
    if !isolated("entry::headless_batch::tests::failed_case_does_not_block_later_independent_logs") {
        return;
    }
    let game = crate::testkit::game_dir().unwrap();
    let dir = std::env::temp_dir().join(format!("aoww-batch-mixed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let input = dir.join("cases.json");
    let manifest = dir.join("manifest.json");
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    let c = dir.join("c.png");
    let cases = serde_json::json!({"cases":[{"country":"GER","art":"placeholder","panel":"techtreeTypo","out":dir.join("bad.png")},
            {"country":"GER","art":"placeholder","panel":"settings","out":a},{"country":"POL","art":"placeholder","panel":"settings","out":b},{"country":"GER","art":"placeholder","panel":"settings","out":c}]});
    std::fs::write(&input, serde_json::to_vec(&cases).unwrap()).unwrap();
    let args = parse_checkout_args(
        [
            "shot-batch".to_string(),
            "--script".into(),
            input.to_string_lossy().into_owned(),
            "--out".into(),
            manifest.to_string_lossy().into_owned(),
            "--game".into(),
            game.to_string_lossy().into_owned(),
            "--size".into(),
            "640x360".into(),
        ]
        .into_iter(),
    )
    .unwrap();
    assert!(run(&args).is_err());
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(v["cases"][0]["status"], "FAILED");
    assert!(v["cases"][0]["error"].as_str().unwrap().contains("panel"));
    assert_eq!(v["cases"][1]["status"], "PASS");
    assert_eq!(v["cases"][2]["status"], "PASS");
    assert_eq!(v["cases"][3]["status"], "PASS");
    assert_ne!(v["cases"][1]["player_id"], v["cases"][2]["player_id"]);
    assert!(dir.join("a.png.assets.tsv").exists() && dir.join("b.png.assets.tsv").exists() && dir.join("c.png.assets.tsv").exists());
    assert_eq!(v["cases"][1]["png_sha256"], v["cases"][3]["png_sha256"]);
    for name in ["cases.json", "manifest.json", "a.png", "b.png", "c.png", "a.png.assets.tsv", "b.png.assets.tsv", "c.png.assets.tsv"] {
        std::fs::remove_file(dir.join(name)).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
