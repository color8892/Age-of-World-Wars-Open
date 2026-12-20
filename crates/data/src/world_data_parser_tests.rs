use super::{load_wargoal_types, parse_state};
use crate::pdx;
use std::collections::HashMap;
use std::path::PathBuf;

#[test]
fn state_history_loads_only_start_date_cores() {
    let (root, _) = pdx::parse(
        "state = { id = 7 state_category = city provinces = { 1 } history = { owner = AAA add_core_of = BBB add_core_of = AAA 1939.1.1 = { add_core_of = CCC } } }",
    );
    let tags = HashMap::from([("AAA".to_owned(), 0), ("BBB".to_owned(), 1), ("CCC".to_owned(), 2)]);
    let state = parse_state(&root, &tags).unwrap().unwrap();
    assert_eq!(state.cores, vec![0, 1]);
    assert_eq!(state.undated_core_order, None, "dated core mutations are not an undated-order contract");
}

#[test]
fn state_history_undated_core_order_preserves_first_occurrence() {
    let tags = HashMap::from([("AAA".to_owned(), 0), ("BBB".to_owned(), 1)]);
    for (history, expected) in [
        ("add_core_of = BBB add_core_of = AAA add_core_of = BBB", vec![1, 0]),
        ("add_core_of = AAA add_core_of = BBB add_core_of = AAA", vec![0, 1]),
    ] {
        let source = format!("state = {{ id = 7 history = {{ {history} }} }}");
        let (root, warnings) = pdx::parse(&source);
        assert!(warnings.is_empty());
        let state = parse_state(&root, &tags).unwrap().unwrap();
        assert_eq!(state.cores, vec![0, 1], "membership remains sorted");
        assert_eq!(state.undated_core_order, Some(expected));
    }
}

#[test]
fn state_history_undated_core_order_rejects_unknown_or_complex_mutations() {
    let tags = HashMap::from([("AAA".to_owned(), 0), ("BBB".to_owned(), 1)]);
    for history in [
        "add_core_of = UNKNOWN",
        "add_core_of = { country = AAA }",
        "add_core_of = rgb { 1 2 3 }",
        "add_core_of != AAA",
        "add_core_of > AAA",
        "add_core_of = AAA remove_core_of = AAA",
        "1935.1.1 = { add_core_of = BBB }",
        "1939.1.1 = { remove_core_of = AAA }",
        "if = { limit = { always = yes } add_core_of = BBB }",
        "AAA = { add_state_core = 7 }",
        "AAA = { if = { limit = { always = yes } remove_state_core = 7 } }",
        "custom = rgb { remove_core_of = AAA }",
    ] {
        let source = format!("state = {{ id = 7 history = {{ {history} }} }}");
        let (root, warnings) = pdx::parse(&source);
        assert!(warnings.is_empty(), "{history}: {warnings:?}");
        assert_eq!(parse_state(&root, &tags).unwrap().unwrap().undated_core_order, None, "{history}");
    }
    for history_field in [
        "history = yes",
        "history != { add_core_of = AAA }",
        "history = rgb { add_core_of = AAA }",
        "history = { add_core_of = AAA } history = { add_core_of = BBB }",
    ] {
        let source = format!("state = {{ id = 7 {history_field} }}");
        let (root, warnings) = pdx::parse(&source);
        assert!(warnings.is_empty(), "{history_field}: {warnings:?}");
        assert_eq!(parse_state(&root, &tags).unwrap().unwrap().undated_core_order, None, "{history_field}");
    }
}

#[test]
fn state_history_undated_core_order_distinguishes_empty_from_unknown() {
    let tags = HashMap::from([("AAA".to_owned(), 0)]);
    for source in ["state = { id = 7 }", "state = { id = 7 history = { owner = AAA } }"] {
        let (root, warnings) = pdx::parse(source);
        assert!(warnings.is_empty());
        assert_eq!(parse_state(&root, &tags).unwrap().unwrap().undated_core_order, Some(vec![]));
    }
    let (root, warnings) = pdx::parse(
        "state = { id = 7 history = { add_core_of = AAA 1939.1.1 = { buildings = { infrastructure = 2 } } if = { limit = { is_core_of = AAA } set_demilitarized_zone = yes } } }",
    );
    assert!(warnings.is_empty());
    assert_eq!(
        parse_state(&root, &tags).unwrap().unwrap().undated_core_order,
        Some(vec![0]),
        "unrelated dated/nested fields are not core mutations"
    );
}

#[test]
fn state_history_reads_state_impassable_not_adjacency_impassable() {
    let tags = HashMap::new();
    let (blocked, _) = pdx::parse(r#"state = { id = 7 impassable = yes provinces = { 1 } }"#);
    assert!(parse_state(&blocked, &tags).unwrap().unwrap().impassable);

    let (adjacency_only, _) = pdx::parse(r#"state = { id = 8 provinces = { 1 } adjacency = { impassable = yes } }"#);
    assert!(!parse_state(&adjacency_only, &tags).unwrap().unwrap().impassable);
}

struct WargoalTypesFixture {
    root: PathBuf,
    temp_root: PathBuf,
}
impl WargoalTypesFixture {
    fn new() -> Self {
        static SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let temp_root = std::fs::canonicalize(std::env::temp_dir()).expect("resolved wargoal fixture TMP");
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = temp_root.join(format!("aoww-wargoal-types-{}-{nonce}-{serial}", std::process::id()));
        // create_dir, rather than create_dir_all, establishes exclusive ownership.
        std::fs::create_dir(&root).expect("new unique wargoal fixture directory");
        Self { root, temp_root }
    }
    fn write(&self, file: &str, text: &str) {
        let dir = self.root.join("common/wargoals");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    }
}
impl Drop for WargoalTypesFixture {
    fn drop(&mut self) {
        let resolved = std::fs::canonicalize(&self.root).expect("resolve owned wargoal fixture before cleanup");
        assert!(resolved != self.temp_root && resolved.starts_with(&self.temp_root), "fixture cleanup must stay below resolved TMP");
        std::fs::remove_dir_all(&resolved).expect("remove only the owned unique wargoal fixture");
    }
}

#[test]
fn wargoal_types_load_expire_column_across_files() {
    let fixture = WargoalTypesFixture::new();
    fixture.write("01_extra.txt", "wargoal_types = { take_state_focus = { expire = 730 threat = 2 } take_state = { threat = 3 } }");
    fixture.write("00_invasion.txt","wargoal_types = { take_state = { expire = 60 } take_state_focus = { expire = 999 } annex_everything = { threat = 0.5 } take_claimed_state = { threat = 0.15 } }");
    let types = load_wargoal_types(&fixture.root).unwrap();
    assert_eq!(
        types.iter().find(|t| t.id == "take_state").unwrap().expire_days,
        None,
        "a later whole definition without expire replaces the earlier timed definition"
    );
    assert_eq!(
        types.iter().find(|t| t.id == "take_state_focus").unwrap().expire_days,
        Some(730),
        "the last definition of a repeated id wins"
    );
    assert_eq!(types.iter().find(|t| t.id == "annex_everything").unwrap().expire_days, None, "no expire means the goal never lapses");
    assert_eq!(types.iter().find(|t| t.id == "take_claimed_state").unwrap().expire_days, None);
    let missing = WargoalTypesFixture::new();
    assert!(load_wargoal_types(&missing.root).unwrap().is_empty(), "no folder, no types");
}

#[test]
fn wargoal_types_same_file_last_definition_and_u32_limits_are_exact() {
    let fixture = WargoalTypesFixture::new();
    fixture.write("00_types.txt","wargoal_types = { goal = { expire = 60 } goal = {} one = { expire = 1 } maximum = { expire = 4294967295 } } wargoal_types = { goal = { expire = 730 } }");
    let types = load_wargoal_types(&fixture.root).unwrap();
    assert_eq!(types.iter().find(|t| t.id == "goal").unwrap().expire_days, Some(730));
    assert_eq!(types.iter().find(|t| t.id == "one").unwrap().expire_days, Some(1));
    assert_eq!(types.iter().find(|t| t.id == "maximum").unwrap().expire_days, Some(u32::MAX));
    assert_eq!(types.iter().filter(|t| t.id == "goal").count(), 1);
    fixture.write("00_types.txt", "wargoal_types = { goal = { expire = 60 } goal = {} }");
    assert_eq!(load_wargoal_types(&fixture.root).unwrap()[0].expire_days, None);
}

#[test]
fn wargoal_types_present_bad_expire_never_becomes_permanent_or_rounded() {
    let fixture = WargoalTypesFixture::new();
    for raw in ["0", "-1", "NaN", "inf", "variable", "0.1", "60.0", "60.5", "4294967296", "999999999999999999999999", "{ value = 60 }"] {
        fixture.write("00_bad.txt", &format!("wargoal_types = {{ goal = {{ expire = {raw} }} }}"));
        assert!(load_wargoal_types(&fixture.root).is_err(), "present bad expire must fail: {raw}");
    }
    for text in ["wargoal_types = { goal = { expire = 60 expire = 730 } }", "wargoal_types = { goal = { expire > 60 } }"] {
        fixture.write("00_bad.txt", text);
        assert!(load_wargoal_types(&fixture.root).is_err(), "ambiguous expiry must fail: {text}");
    }
}

#[test]
fn wargoal_types_present_bad_structure_and_parse_errors_are_hard_failures() {
    let fixture = WargoalTypesFixture::new();
    for text in [
        "wargoal_types = yes",
        "wargoal_types = rgb { goal = {} }",
        "wargoal_types = { goal = yes }",
        "wargoal_types = { orphan }",
        "wargoal_types = { goal = { expire = 60 }",
        "wargoal_types > { goal = {} }",
        "wargoal_types = { goal > {} }",
    ] {
        fixture.write("00_bad.txt", text);
        assert!(load_wargoal_types(&fixture.root).is_err(), "present malformed wargoal definition must fail: {text}");
    }
}

#[test]
fn wargoal_types_present_directory_and_file_io_failures_are_not_missing_data() {
    let not_directory = WargoalTypesFixture::new();
    std::fs::create_dir(not_directory.root.join("common")).unwrap();
    std::fs::write(not_directory.root.join("common/wargoals"), "not a directory").unwrap();
    assert!(load_wargoal_types(&not_directory.root).is_err());
    let unreadable_file = WargoalTypesFixture::new();
    std::fs::create_dir_all(unreadable_file.root.join("common/wargoals/00_bad.txt")).unwrap();
    assert!(load_wargoal_types(&unreadable_file.root).is_err(), "a .txt directory cannot be silently skipped as an unreadable source file");
}
