//! Country declaration identity survives duplicate entries without index drift.
use super::{Country, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn load_countries(path: &Path) -> (Vec<Country>, HashMap<String, u16>) {
    super::load_countries(path, |_, _, _| {}, |entries, common| entries.iter().map(|e| e.load(common)).collect())
}

#[test]
fn duplicate_diagnostics_keep_first_source_and_warn_only_once_per_tag() {
    let mut game = Game::new();
    game.write("common/country_tags/01.txt", r#"AAA = "countries/a.txt" BBB = "countries/b.txt""#);
    game.write("common/country_tags/02.txt", r#"AAA = "countries/c.txt" BBB = "countries/d.txt" AAA = "countries/e.txt""#);
    let mut warnings = Vec::new();
    super::load_countries(
        game.path(),
        |tag, file, first| {
            assert!(file.ends_with("02.txt"));
            assert!(first.ends_with("01.txt"));
            warnings.push(tag.to_owned());
        },
        |entries, common| entries.iter().map(|e| e.load(common)).collect(),
    );
    assert_eq!(warnings, ["AAA", "BBB"]);
}

struct Game {
    root: PathBuf,
    files: Vec<PathBuf>,
}

impl Game {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root =
            std::env::temp_dir().join(format!("aoww-country-declarations-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(root.join("common/country_tags")).unwrap();
        std::fs::create_dir_all(root.join("common/countries")).unwrap();
        Self { root, files: Vec::new() }
    }

    fn write(&mut self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        std::fs::write(&path, text).unwrap();
        self.files.push(path);
    }

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        for path in &self.files {
            let _ = std::fs::remove_file(path);
        }
        // Only known empty fixture directories are removed; no recursive delete.
        for relative in ["common/country_tags", "common/countries", "common", ""] {
            let _ = std::fs::remove_dir(self.root.join(relative));
        }
    }
}

#[test]
fn country_declarations_same_file_keep_first_path_and_unique_ordinals() {
    let mut game = Game::new();
    game.write(
        "common/country_tags/00_tags.txt",
        r#"
            AAA = "countries/first.txt"
            BBB = "countries/b.txt"
            AAA = "countries/replacement.txt"
            CCC = "countries/c.txt"
            AAA = "countries/replacement.txt"
        "#,
    );
    game.write("common/countries/first.txt", "color = { 1 2 3 } color_ui = { 4 5 6 }");
    game.write("common/countries/replacement.txt", "color = { 91 92 93 }");
    game.write("common/countries/b.txt", "color = { 11 12 13 }");
    game.write("common/countries/c.txt", "color = { 21 22 23 }");

    let (countries, index) = load_countries(game.path());
    assert_eq!(countries.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(), ["AAA", "BBB", "CCC"]);
    assert_eq!((index["AAA"], index["BBB"], index["CCC"]), (0, 1, 2));
    assert_eq!(countries[0].color, [1, 2, 3]);
    assert_eq!(countries[0].ui_color, Some([4, 5, 6]));
    assert_eq!(index.len(), countries.len());
}

#[test]
fn country_declarations_cross_file_duplicates_do_not_shift_later_countries() {
    let mut game = Game::new();
    // Deliberately create the extension first. Existing sorted file enumeration
    // remains in place; this test does not assert native mount-order parity.
    game.write(
        "common/country_tags/20_extension.txt",
        r#"AAA = "countries/replacement.txt" CCC = "countries/c.txt" BBB = "countries/replacement.txt" DDD = "countries/d.txt""#,
    );
    game.write("common/country_tags/00_base.txt", r#"AAA = "countries/a.txt" BBB = "countries/b.txt""#);
    for (name, text) in [
        ("a", "color = { 1 2 3 }"),
        ("b", "color = { 4 5 6 }"),
        ("c", "color = { 7 8 9 }"),
        ("d", "color = { 10 11 12 }"),
        ("replacement", "color = { 90 91 92 }"),
    ] {
        game.write(&format!("common/countries/{name}.txt"), text);
    }

    let (countries, index) = load_countries(game.path());
    assert_eq!(countries.iter().map(|c| c.tag.as_str()).collect::<Vec<_>>(), ["AAA", "BBB", "CCC", "DDD"]);
    for (at, country) in countries.iter().enumerate() {
        assert_eq!(index[&country.tag] as usize, at);
    }
    assert_eq!(countries[0].color, [1, 2, 3]);
    assert_eq!(countries[1].color, [4, 5, 6]);
    assert_eq!(countries[3].color, [10, 11, 12]);
}

#[test]
fn country_declarations_color_overrides_target_the_unique_first_country() {
    let mut game = Game::new();
    game.write("common/country_tags/tags.txt", r#"AAA = "countries/first.txt" AAA = "countries/other.txt" BBB = "countries/b.txt""#);
    game.write("common/countries/first.txt", "color = { 1 2 3 } color_ui = { 4 5 6 }");
    game.write("common/countries/other.txt", "color = { 91 92 93 } color_ui = { 94 95 96 }");
    game.write("common/countries/b.txt", "color = { 11 12 13 }");
    game.write("common/countries/colors.txt", "AAA = { color = { 21 22 23 } } BBB = { color_ui = { 31 32 33 } }");

    let (countries, index) = load_countries(game.path());
    assert_eq!(countries.len(), 2);
    assert_eq!((index["AAA"], index["BBB"]), (0, 1));
    assert_eq!(countries[0].color, [21, 22, 23]);
    assert_eq!(countries[0].ui_color, Some([4, 5, 6]));
    assert_eq!(countries[1].color, [11, 12, 13]);
    assert_eq!(countries[1].ui_color, Some([31, 32, 33]));
}

#[test]
fn country_declarations_missing_first_path_keeps_existing_fallback_and_admission() {
    let mut game = Game::new();
    game.write(
        "common/country_tags/tags.txt",
        r#"
            AB = "countries/available.txt"
            AAA = "countries/not_a_script.data"
            AAA = "countries/missing.txt"
            AAA = "countries/available.txt"
            BBB = "countries/available.txt"
            CCC = { unsupported = yes }
        "#,
    );
    game.write("common/countries/available.txt", "color = { 1 2 3 }");

    let (countries, index) = load_countries(game.path());
    assert_eq!(countries.len(), 2);
    assert_eq!((index["AAA"], index["BBB"]), (0, 1));
    assert_eq!(countries[0].color, [128; 3]);
    assert_eq!(countries[0].ui_color, None);
    assert_eq!(countries[1].color, [1, 2, 3]);
    assert!(!index.contains_key("AB") && !index.contains_key("CCC"));
}
