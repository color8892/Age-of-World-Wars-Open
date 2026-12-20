//! Static loader tests; fixtures contain original synthetic text, never copied game data.

use super::*;

fn parse(text: &str) -> SharingCatalog {
    parse_source(Path::new("fixture.txt"), text).unwrap()
}

fn group(id: &str, bonus: &str, extra: &str) -> String {
    format!("technology_sharing_group = {{ id = {id} research_sharing_per_country_bonus = {bonus} {extra} }}")
}

/// Expected inputs come from the directory and pdx parser, never SharingCatalog::sources.
/// The parser is shared infrastructure; file discovery, declaration counting and precedence
/// are independently reconstructed here so a dropped file/group cannot shrink the oracle.
fn assert_catalog_matches_source_inventory(game_dir: &Path, data: &SharingCatalog) -> (usize, usize, usize) {
    let directory = game_dir.join("common/technology_sharing");
    let mut files = std::fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("txt")))
        .collect::<Vec<_>>();
    files.sort();
    assert!(!files.is_empty(), "installed sharing files must not silently skip");
    let actual_files = data.sources.iter().map(|(path, _)| path).collect::<Vec<_>>();
    assert_eq!(
        actual_files,
        files.iter().collect::<Vec<_>>(),
        "loader must visit every independently discovered file, including empty files"
    );

    let mut latest = BTreeMap::new();
    let mut declarations = 0;
    let mut replacements = Vec::new();
    for file in &files {
        let text = pdx::read_text(file).unwrap();
        let (root, warnings) = pdx::parse(&text);
        assert!(warnings.is_empty(), "source {}: {warnings:?}", file.display());
        for (item, entry) in root.items.iter().enumerate().filter(|(_, entry)| entry.key == Some("technology_sharing_group")) {
            let body = entry.value.as_block().expect("source group must be a block");
            let id = body.get_str("id").expect("source group must have an ID").to_owned();
            let source = Source { file: file.clone(), item };
            declarations += 1;
            if let Some(previous) = latest.insert(id.clone(), source.clone()) {
                replacements.push((id, source, previous));
            }
        }
    }
    assert_eq!(
        data.groups.keys().collect::<Vec<_>>(),
        latest.keys().collect::<Vec<_>>(),
        "all unique raw source IDs must be present, without extra IDs"
    );
    let actual_replacements = data
        .diagnostics
        .iter()
        .filter_map(|d| match &d.kind {
            DiagnosticKind::OverriddenGroup { previous } => {
                Some((d.group.clone().expect("replacement must identify the group"), d.source.clone(), previous.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(actual_replacements, replacements, "every original declaration must preserve its immediate predecessor, in source order");
    assert_eq!(data.declarations.len(), declarations);

    for file in &files {
        let actual_root = &data.sources.iter().find(|(path, _)| path == file).expect("independent source file is missing").1;
        // Read again rather than using the loader's copied AST to generate expected definitions.
        let text = pdx::read_text(file).unwrap();
        let (root, _) = pdx::parse(&text);
        assert_raw_matches_parser(actual_root, &root);
        for (item, entry) in root.items.iter().enumerate().filter(|(_, entry)| entry.key == Some("technology_sharing_group")) {
            let body = entry.value.as_block().unwrap();
            let id = body.get_str("id").unwrap();
            let source = Source { file: file.clone(), item };
            if latest.get(id) != Some(&source) {
                continue;
            }
            let definition = data.get(id).expect("independent source ID is missing");
            assert_eq!(definition.source, source);
            assert_raw_matches_parser(&definition.raw, body);
            assert_eq!(definition.name.as_deref(), body.get_str("name"));
            assert_eq!(definition.desc.as_deref(), body.get_str("desc"));
            assert_eq!(definition.picture.as_deref(), body.get_str("picture"));
            assert_eq!(
                definition.per_country_bonus,
                PerCountryBonus::Literal(
                    body.get_f64("research_sharing_per_country_bonus").expect("source bonus must be numeric in this inventory")
                )
            );
            let categories = body
                .get_block("categories")
                .map(|block| block.values().map(|value| value.as_str().unwrap()).collect::<Vec<_>>())
                .unwrap_or_default();
            assert_eq!(definition.categories, categories);
            match (definition.available.as_ref(), body.get_block("available")) {
                (None, None) => {}
                (Some(actual), Some(expected)) => assert_raw_matches_parser(actual, expected),
                _ => panic!("availability presence mismatch for {id}"),
            }
        }
    }
    (files.len(), declarations, latest.len())
}

/// Compares the original borrowed AST directly, without RawBlock::from_block.
fn assert_raw_matches_parser(actual: &RawBlock, expected: &pdx::Block<'_>) {
    assert_eq!(actual.items.len(), expected.items.len());
    for (actual, expected) in actual.items.iter().zip(&expected.items) {
        assert_eq!(actual.key.as_deref(), expected.key);
        assert_eq!(actual.op, expected.op);
        match (&actual.value, &expected.value) {
            (RawValue::Scalar(actual), pdx::Value::Scalar(expected)) | (RawValue::Quoted(actual), pdx::Value::Quoted(expected)) => {
                assert_eq!(actual.as_str(), *expected)
            }
            (RawValue::Block(actual), pdx::Value::Block(expected)) => assert_raw_matches_parser(actual, expected),
            (RawValue::Tagged(actual_tag, actual), pdx::Value::Tagged(expected_tag, expected)) => {
                assert_eq!(actual_tag.as_str(), *expected_tag);
                assert_raw_matches_parser(actual, expected);
            }
            _ => panic!("raw AST value variant mismatch"),
        }
    }
}

#[test]
fn exact_ids_localisation_and_distinct_rates_survive_source_drop() {
    let data = {
        let text = format!(
            "{} {}",
            group("Group_A", "0.05", "name = group_name desc = group_desc picture = GFX_group"),
            group("group_a", "0.2", "")
        );
        parse(&text)
    };
    let definition = data.get("Group_A").unwrap();
    assert_eq!(definition.name.as_deref(), Some("group_name"));
    assert_eq!(definition.desc.as_deref(), Some("group_desc"));
    assert_eq!(definition.picture.as_deref(), Some("GFX_group"));
    assert_eq!(definition.per_country_bonus, PerCountryBonus::Literal(0.05));
    assert_eq!(data.get("group_a").unwrap().per_country_bonus, PerCountryBonus::Literal(0.2));
    assert!(data.get("GROUP_A").is_none());
    assert!(data.diagnostics.is_empty());
}

#[test]
fn category_order_duplicates_and_absent_empty_availability_remain_distinct() {
    let data = parse(&format!(
        "{} {} {}",
        group("absent", "0.1", ""),
        group("empty", "0.1", "available = {} categories = {}"),
        group("ordered", "0.1", "categories = { armor \"Naval_Equipment\" armor }")
    ));
    assert!(data.get("absent").unwrap().available.is_none());
    assert_eq!(data.get("empty").unwrap().available, Some(RawBlock::default()));
    assert_eq!(data.get("ordered").unwrap().categories, ["armor", "Naval_Equipment", "armor"]);
}

#[test]
fn availability_retains_nested_scopes_comparisons_constants_quotes_and_tags() {
    let text = group(
        "scoped",
        "0.1",
        r#"available = {
        has_dlc = "Unregistered Pack"
        compare_autonomy_state > autonomy_puppet
        GER = { NOT = { has_war_with = ROOT } }
        if = { limit = { original_tag = ROM } unknown_trigger = @unresolved }
        unknown_colour = rgb { 1 2 3 }
    }"#,
    );
    let data = parse(&text);
    let ast = data.get("scoped").unwrap().available.as_ref().unwrap();
    assert_eq!(ast.items[0].value, RawValue::Quoted("Unregistered Pack".into()));
    assert_eq!(ast.items[1].op, Op::Gt);
    assert_eq!(ast.items[2].key.as_deref(), Some("GER"));
    let RawValue::Block(conditional) = &ast.items[3].value else { panic!("lost if block") };
    assert_eq!(conditional.items[1].value, RawValue::Scalar("@unresolved".into()));
    assert!(matches!(&ast.items[4].value, RawValue::Tagged(tag, values) if tag == "rgb" && values.items.len() == 3));
    // Parsing neither interprets DLC ownership nor declares any arbitrary trigger supported.
    assert!(data.diagnostics.is_empty());
}

#[test]
fn unsupported_fields_and_root_data_are_retained_with_provenance() {
    let data = parse(&format!(
        "@base = 0.1 {} future_root = {{ a != B }}",
        group("continuous", "0.1", "is_faction_sharing = yes future_field = { value >= 3 }")
    ));
    let definition = data.get("continuous").unwrap();
    assert_eq!(definition.raw.items[2].key.as_deref(), Some("is_faction_sharing"));
    assert_eq!(definition.raw.items[3].key.as_deref(), Some("future_field"));
    assert_eq!(data.sources[0].1.items.len(), 3);
    assert_eq!(definition.source.item, 1);
    assert_eq!(data.diagnostics.iter().filter(|d| d.kind == DiagnosticKind::UnsupportedField).count(), 2);
    assert_eq!(data.diagnostics.iter().filter(|d| d.kind == DiagnosticKind::UnsupportedRootItem).count(), 2);
    assert!(data.diagnostics.iter().all(|d| d.source.file == Path::new("fixture.txt")));
}

#[test]
fn unresolved_bonus_is_explicit_and_not_guessed_or_substituted() {
    let data = parse(&format!("@base = 0.25 {}", group("unresolved", "@base", "")));
    assert_eq!(data.get("unresolved").unwrap().per_country_bonus, PerCountryBonus::Unresolved("@base".into()));
    assert!(data.diagnostics.iter().any(|d| d.kind == DiagnosticKind::UnresolvedBonus));
}

#[test]
fn malformed_known_schema_and_syntax_are_errors() {
    for text in [
        "technology_sharing_group = {}".to_owned(),
        "technology_sharing_group = scalar".to_owned(),
        group("missing", "0.1", "id = another"),
        group("bad_categories", "0.1", "categories = armor"),
        group("bad_category", "0.1", "categories = { armor = yes }"),
        group("bad_availability", "0.1", "available = yes"),
        group("bad_metadata", "0.1", "name = {}"),
        group("nan", "NaN", ""),
        group("infinite", "inf", ""),
        "technology_sharing_group = { id = unclosed research_sharing_per_country_bonus = 0.1".to_owned(),
        "technology_sharing_group = { id > wrong research_sharing_per_country_bonus = 0.1 }".to_owned(),
        "technology_sharing_group = { id = missing_bonus }".to_owned(),
    ] {
        let failure = parse_source(Path::new("bad.txt"), &text).expect_err(&text);
        assert_eq!(failure.file, Path::new("bad.txt"));
        assert!(!failure.message.is_empty());
    }
}

#[test]
fn repeated_id_replaces_whole_definition_without_merging_stale_fields() {
    let data = parse(&format!("{} {}", group("same", "0.1", "categories = { armor } available = { tag = GER }"), group("same", "0.2", "")));
    assert_eq!(data.groups.len(), 1);
    let definition = data.get("same").unwrap();
    assert_eq!(definition.per_country_bonus, PerCountryBonus::Literal(0.2));
    assert!(definition.categories.is_empty());
    assert!(definition.available.is_none());
    assert_eq!(definition.source.item, 1);
    assert!(matches!(&data.diagnostics[0].kind, DiagnosticKind::OverriddenGroup { previous } if previous.item == 0));
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path =
            std::env::temp_dir().join(format!("aoww-tech-sharing-{}-{stamp}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join("common/technology_sharing").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The root was exclusively created in new(); never removes an existing fixture.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn sorted_files_override_by_id_independently_of_creation_order() {
    let fixture = Fixture::new();
    fixture.write("02_dlc.txt", &group("same", "0.2", ""));
    fixture.write("00_base.txt", &group("same", "0.1", "categories = { armor }"));
    fixture.write("notes.md", "not script");
    fixture.write("99_directory.txt/ignored.txt", "not a direct file");
    let data = load(&fixture.0).unwrap();
    assert_eq!(data.sources.len(), 2);
    let definition = data.get("same").unwrap();
    assert!(definition.source.file.ends_with("02_dlc.txt"));
    assert_eq!(definition.per_country_bonus, PerCountryBonus::Literal(0.2));
    assert!(definition.categories.is_empty());
    assert!(matches!(&data.diagnostics[0].kind, DiagnosticKind::OverriddenGroup { previous } if previous.file.ends_with("00_base.txt")));
}

#[test]
fn eleven_synthetic_numbered_sources_keep_every_definition_and_ast() {
    let fixture = Fixture::new();
    for number in (0..11).rev() {
        fixture.write(
            &format!("{number:02}_groups.txt"),
            &group(&format!("group_{number}"), "0.05", "available = { has_dlc = \"Synthetic DLC\" }"),
        );
    }
    let data = load(&fixture.0).unwrap();
    assert_eq!(assert_catalog_matches_source_inventory(&fixture.0, &data), (11, 11, 11));
    assert_eq!(data.sources.len(), 11);
    assert_eq!(data.groups.len(), 11);
    assert!(data.diagnostics.is_empty());
    assert!(data.groups.values().all(|d| d.available.as_ref().unwrap().items[0].value == RawValue::Quoted("Synthetic DLC".into())));
}

#[test]
fn independent_inventory_counts_empty_sources_and_whole_definition_overrides() {
    let fixture = Fixture::new();
    fixture.write("02_empty.txt", "# deliberately empty source must still be visited");
    fixture.write("01_override.txt", &group("same", "0.2", ""));
    fixture.write(
        "00_base.txt",
        &format!("{} {}", group("same", "0.1", "categories = { armor } available = { tag = GER }"), group("Other", "0.05", "")),
    );
    let data = load(&fixture.0).unwrap();
    assert_eq!(assert_catalog_matches_source_inventory(&fixture.0, &data), (3, 3, 2));
    let replaced = data.get("same").unwrap();
    assert!(replaced.categories.is_empty());
    assert!(replaced.available.is_none());
    assert!(replaced.source.file.ends_with("01_override.txt"));
}

#[test]
fn cross_file_and_repeated_declarations_preserve_a_to_b_to_c_chain() {
    let fixture = Fixture::new();
    fixture.write(
        "01_later.txt",
        &format!(
            "{} {}",
            group("same", "0.2", "name = B categories = { electronics } available = { tag = ENG }"),
            group("same", "0.3", "name = C")
        ),
    );
    fixture.write("00_earlier.txt", &group("same", "0.1", "name = A categories = { armor } available = { tag = GER }"));
    let data = load(&fixture.0).unwrap();
    // Independent parser inventory checks both exact adjacent links and their order.
    assert_eq!(assert_catalog_matches_source_inventory(&fixture.0, &data), (2, 3, 1));
    let final_definition = data.get("same").unwrap();
    assert_eq!(final_definition.name.as_deref(), Some("C"));
    assert_eq!(final_definition.per_country_bonus, PerCountryBonus::Literal(0.3));
    assert!(final_definition.categories.is_empty());
    assert!(final_definition.available.is_none());
    assert_eq!(final_definition.source.item, 1);
    let b = &data.diagnostics[0];
    let c = &data.diagnostics[1];
    assert!(b.source.file.ends_with("01_later.txt") && b.source.item == 0);
    assert!(
        matches!(&b.kind, DiagnosticKind::OverriddenGroup { previous } if previous.file.ends_with("00_earlier.txt") && previous.item == 0)
    );
    assert!(matches!(&c.kind, DiagnosticKind::OverriddenGroup { previous } if previous == &b.source));
}

#[test]
fn three_same_id_declarations_in_one_file_keep_the_full_chain() {
    let fixture = Fixture::new();
    let text = format!(
        "{} {} {}",
        group("same", "0.1", "name = A categories = { armor }"),
        group("same", "0.2", "name = B available = { tag = ENG }"),
        group("same", "0.3", "name = C")
    );
    fixture.write("00_repeated.txt", &text);
    let from_file = load(&fixture.0).unwrap();
    assert_eq!(assert_catalog_matches_source_inventory(&fixture.0, &from_file), (1, 3, 1));
    let from_text = parse_source(&fixture.0.join("common/technology_sharing/00_repeated.txt"), &text).unwrap();
    assert_eq!(from_text, from_file, "parse_source and directory merge must agree on the complete declaration chain");
    assert_eq!(from_file.get("same").unwrap().name.as_deref(), Some("C"));
    assert!(from_file.get("same").unwrap().categories.is_empty());
    assert!(from_file.get("same").unwrap().available.is_none());
}

#[test]
fn missing_directory_and_malformed_present_data_cannot_silently_skip() {
    let fixture = Fixture::new();
    assert!(load(&fixture.0).is_err());
    fixture.write("00_valid.txt", &group("valid", "0.1", ""));
    fixture.write("01_broken.txt", "technology_sharing_group = {");
    let failure = load(&fixture.0).unwrap_err();
    assert!(failure.file.ends_with("01_broken.txt"));
}

#[test]
fn file_loader_handles_utf8_bom_without_mutating_localisation_ids() {
    let fixture = Fixture::new();
    fixture.write("00_bom.txt", &format!("\u{feff}{}", group("MixedCase", "0.15", "name = MixedCase_name")));
    assert_eq!(load(&fixture.0).unwrap().get("MixedCase").unwrap().name.as_deref(), Some("MixedCase_name"));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; set AOWW_DATA_DIR and AOWW_REQUIRE_DATA=1")]
fn real_data_every_discovered_source_retains_definitions_and_availability() {
    let Some(game_dir) = pdx::test_game_dir() else {
        return;
    };
    let data = load(&game_dir).unwrap();
    let (files, declarations, unique_ids) = assert_catalog_matches_source_inventory(&game_dir, &data);
    // These figures are computed from this installation, not blindly pinned to 11/90.
    eprintln!("independent technology-sharing inventory: {files} files, {declarations} declarations, {unique_ids} unique IDs");
    // Concrete installed examples; this is parser evidence, never gameplay eligibility evidence.
    assert_eq!(data.get("commonwealth_research").unwrap().per_country_bonus, PerCountryBonus::Literal(0.1));
    assert_eq!(data.get("tizard_mission").unwrap().categories, ["electronics", "radar_tech"]);
    assert!(data.diagnostics.iter().any(|d| d.group.as_deref() == Some("continuous_tech_share")
        && d.key.as_deref() == Some("is_faction_sharing")
        && d.kind == DiagnosticKind::UnsupportedField));
}
