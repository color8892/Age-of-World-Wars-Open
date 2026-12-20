use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const MANIFEST: &str = "name = test_pack\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = own\n";

fn pack(label: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let root = std::env::temp_dir().join(format!("aoww-pack-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["map", "history/states", "history/countries", "common/country_tags", "localisation/english"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    for file in ["map/definition.csv", "map/provinces.bmp", "map/adjacencies.csv", "history/states/1.txt"] {
        std::fs::write(root.join(file), "x").unwrap();
    }
    std::fs::write(root.join("history/countries/AAA.txt"), "capital = 1\n").unwrap();
    std::fs::write(root.join("common/country_tags/tags.txt"), "AAA = \"countries/AAA.txt\"\n").unwrap();
    std::fs::write(root.join("localisation/english/l_english.yml"), "l_english:\n").unwrap();
    std::fs::write(root.join("pack.txt"), MANIFEST).unwrap();
    root
}

#[test]
fn manifest_parses_all_fields() {
    let manifest = parse_manifest(MANIFEST).unwrap();
    assert_eq!(manifest.name, "test_pack");
    assert_eq!(manifest.languages, ["english"]);
    assert_eq!((manifest.source, manifest.start_date.as_str(), manifest.declared), (Source::Own, "1936.1.1", true));
}

#[test]
fn manifest_rejects_each_bad_field_with_its_name() {
    for (from, to, expected) in [
        ("pack_format = 1", "pack_format = 2", "unsupported pack_format 2"),
        ("pack_format = 1\n", "", "missing `pack_format`"),
        ("start_date = 1936.1.1", "start_date = 1936-01-01", "not YYYY.M.D"),
        ("start_date = 1936.1.1", "start_date = 1936.13.1", "not YYYY.M.D"),
        ("languages = { english }", "languages = { }", "at least one language"),
        ("source = own", "source = mine", "must be `own` or `original`"),
        ("name = test_pack\n", "", "missing `name`"),
    ] {
        let error = parse_manifest(&MANIFEST.replace(from, to)).unwrap_err();
        assert!(error.contains(expected), "{error} should mention {expected}");
    }
}

#[test]
fn complete_pack_validates_and_counts_parsed_files() {
    let root = pack("complete");
    let report = validate(&root);
    assert!(report.ok(), "{:?}", report.errors);
    assert_eq!(report.files_parsed, 3);
    assert_eq!(report.parse_warnings, 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_pieces_are_each_reported() {
    let root = pack("missing");
    std::fs::remove_file(root.join("map/provinces.bmp")).unwrap();
    std::fs::remove_dir_all(root.join("history/countries")).unwrap();
    std::fs::remove_dir_all(root.join("localisation/english")).unwrap();
    let errors = validate(&root).errors.join("\n");
    assert!(errors.contains("missing required file `map/provinces.bmp`"), "{errors}");
    assert!(errors.contains("missing required directory `history/countries`"), "{errors}");
    assert!(errors.contains("declared language `english`"), "{errors}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn empty_required_directory_and_bad_manifest_fail() {
    let root = pack("empty");
    std::fs::remove_file(root.join("history/states/1.txt")).unwrap();
    std::fs::write(root.join("pack.txt"), "pack_format = 9\n").unwrap();
    let errors = validate(&root).errors.join("\n");
    assert!(errors.contains("required directory `history/states` is empty"), "{errors}");
    assert!(errors.contains("unsupported pack_format 9"), "{errors}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn directory_without_manifest_is_an_undeclared_original_install() {
    let root = pack("implicit");
    std::fs::remove_file(root.join("pack.txt")).unwrap();
    let report = validate(&root);
    assert!(!report.manifest.declared);
    assert_eq!(report.manifest.source, Source::Original);
    assert!(report.ok(), "{:?}", report.errors);
    std::fs::remove_dir_all(root).unwrap();
}
