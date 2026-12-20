use super::*;

fn loc(language: &str) -> Loc {
    Loc { language: format!("l_{language}"), entries: HashMap::new() }
}

#[test]
fn parses_entries() {
    assert_eq!(parse_line(r#" LOBBY: "大厅""#), Some(("LOBBY", "大厅".to_string())));
    assert_eq!(parse_line(r#" KEY:0 "say \"hi\"\nnext""#), Some(("KEY", "say \"hi\"\nnext".to_string())));
    assert_eq!(parse_line("l_simp_chinese:"), None);
    assert_eq!(parse_line(" # comment: \"x\""), None);
}

#[test]
fn a_text_overlay_replaces_only_the_keys_it_names() {
    let root = std::env::temp_dir().join(format!("aoww-loc-overlay-{}", std::process::id()));
    let (game, overlay) = (root.join("game"), root.join("overlay"));
    std::fs::create_dir_all(game.join("localisation/english")).unwrap();
    std::fs::create_dir_all(overlay.join("english")).unwrap();
    std::fs::write(game.join("localisation/english/a_l_english.yml"), "l_english:\n KEEP: \"kept\"\n BRAND: \"old name\"\n").unwrap();
    std::fs::write(overlay.join("english/z_l_english.yml"), "l_english:\n BRAND: \"new name\"\n").unwrap();
    let plain = Loc::load_with_overlay(&game, "english", None);
    assert_eq!((plain.resolve("KEEP"), plain.resolve("BRAND")), ("kept".into(), "old name".into()));
    let layered = Loc::load_with_overlay(&game, "english", Some(&overlay));
    assert_eq!((layered.resolve("KEEP"), layered.resolve("BRAND")), ("kept".into(), "new name".into()));
    // A language the overlay has no folder for is left alone.
    std::fs::create_dir_all(game.join("localisation/french")).unwrap();
    std::fs::write(game.join("localisation/french/a_l_french.yml"), "l_french:\n BRAND: \"ancien\"\n").unwrap();
    assert_eq!(Loc::load_with_overlay(&game, "french", Some(&overlay)).resolve("BRAND"), "ancien");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_engine_table_covers_its_own_text_in_both_languages() {
    let zh = loc("simp_chinese");
    let en = loc("english");
    // Notices carry the canonical Chinese as their key.
    assert_eq!(zh.text("没有空闲的民用工厂"), "沒有空閒的民用工廠");
    assert_eq!(en.text("没有空闲的民用工厂"), "No free civilian factories");
    // A symbolic key with placeholders.
    let text = en.template("NOTICE_DEPLOY_AIRCRAFT", &[("COUNT", "100")]);
    assert!(text.contains("100") && text.contains("air bases"), "{text}");
    // Unknown text is passed through, and the game's own entries are kept
    // for `text` to resolve (the table is only a fallback).
    assert_eq!(en.text("SOME_UNKNOWN_THING"), "SOME_UNKNOWN_THING");
    let mut with_game = loc("english");
    with_game.entries.insert("THREAT_CB_WAR".into(), "Declared war on $TARGET$".into());
    with_game.entries.insert("TARGET".into(), "Poland".into());
    assert_eq!(with_game.text("THREAT_CB_WAR"), "Declared war on Poland");
    // The date pattern differs per language; month names come from the game.
    assert!(en.text("ENGINE_DATE").starts_with("$DAY$"));
    assert!(zh.text("ENGINE_DATE").starts_with("$YEAR$年"));
}

#[test]
fn every_engine_key_has_both_languages() {
    let mut keys = std::collections::BTreeSet::new();
    for (key, zh, en) in ENGINE_TEXTS {
        assert!(keys.insert(*key), "duplicate engine localisation key: {key}");
        assert!(!key.is_empty() && !zh.is_empty() && !en.is_empty(), "{key} is incomplete");
        assert_ne!(zh, en, "{key} was not translated");
        assert!(Loc::engine_text("l_simp_chinese", key) == Some(*zh));
        assert!(Loc::engine_text("l_english", key) == Some(*en));
    }
}

#[test]
fn the_table_is_not_shadowed_by_a_real_loc_file() {
    // `Loc::text` prefers the game's entries, so an engine key must not look
    // like a game key: those are ASCII, the canonical ones are Chinese.
    for (key, _, _) in ENGINE_TEXTS {
        if key.starts_with("ENGINE_") || key.starts_with("NOTICE_") {
            assert!(key.is_ascii(), "{key}");
        }
    }
}
