use super::{Environment, Origin, Request, list_packs, pack_roots, packs_dir, select_with, validate_name};
use std::path::{Path, PathBuf};

const OWN: &str = "name = {NAME}\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = own\n";
const ORIGINAL: &str = "name = {NAME}\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = original\n";

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aoww-pack-select-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_pack(dir: &Path, name: &str, manifest: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("pack.txt"), manifest.replace("{NAME}", name)).unwrap();
}

/// A world with `<root>/bin/aoww.exe`, and `<root>/local` standing in for `%LOCALAPPDATA%`.
fn env(root: &Path) -> Environment {
    Environment { exe: Some(root.join("bin/aoww.exe")), local_app_data: Some(root.join("local").into_os_string()), ..Default::default() }
}

fn fallback() -> PathBuf {
    PathBuf::from("development-install")
}

fn pick(request: &Request, environment: &Environment) -> Result<super::Selection, String> {
    select_with(request, environment, &fallback)
}

fn named(name: &str) -> Request {
    Request { pack: Some(name.into()), ..Default::default() }
}

#[test]
fn name_is_found_beside_the_executable_and_the_nearest_directory_wins() {
    let root = scratch("nearest");
    write_pack(&root.join("content/open"), "open", OWN);
    write_pack(&root.join("bin/content/open"), "open", OWN);
    let got = pick(&named("open"), &env(&root)).unwrap();
    assert_eq!(got.dir, root.join("bin/content/open"));
    assert_eq!(got.origin, Origin::PackFlag("open".into()));
    assert_eq!(got.also_found, vec![root.join("content/open")], "the parent's copy is reported as shadowed");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn name_is_found_in_the_per_user_pack_directory_after_the_executable_roots() {
    let root = scratch("local");
    let local = root.join("local/AgeOfWorldWars/packs/open");
    write_pack(&local, "open", OWN);
    let got = pick(&named("open"), &env(&root)).unwrap();
    assert_eq!(got.dir, local);
    assert!(got.also_found.is_empty());
    write_pack(&root.join("content/open"), "open", OWN);
    let got = pick(&named("open"), &env(&root)).unwrap();
    assert_eq!(got.dir, root.join("content/open"), "beside the executable shadows the per-user copy");
    assert_eq!(got.also_found, vec![local]);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn packs_dir_variable_is_the_only_root_when_set() {
    let root = scratch("packsdir");
    write_pack(&root.join("content/open"), "open", OWN);
    let mut environment = env(&root);
    environment.packs_dir = Some(root.join("elsewhere").into_os_string());
    assert_eq!(packs_dir(&environment), Some(root.join("elsewhere")));
    assert_eq!(pack_roots("open", &environment), vec![root.join("elsewhere/open")]);
    let error = pick(&named("open"), &environment).unwrap_err();
    assert!(error.contains("not found") && error.contains("elsewhere"), "{error}");
    write_pack(&root.join("elsewhere/open"), "open", OWN);
    assert_eq!(pick(&named("open"), &environment).unwrap().dir, root.join("elsewhere/open"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn unknown_name_is_an_error_that_lists_the_searched_directories_and_never_falls_back() {
    let root = scratch("unknown");
    write_pack(&root.join("content/own"), "own", OWN);
    let error = pick(&named("missing"), &env(&root)).unwrap_err();
    assert!(error.contains("pack \"missing\" not found"), "{error}");
    assert!(error.contains("content") && error.contains("packs"), "lists every root: {error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_directory_without_a_manifest_is_skipped_and_an_original_manifest_is_refused() {
    let root = scratch("manifest");
    std::fs::create_dir_all(root.join("bin/content/open")).unwrap();
    write_pack(&root.join("content/open"), "open", OWN);
    assert_eq!(
        pick(&named("open"), &env(&root)).unwrap().dir,
        root.join("content/open"),
        "no pack.txt: the nearer directory is not a pack"
    );
    write_pack(&root.join("bin/content/open"), "open", ORIGINAL);
    let error = pick(&named("open"), &env(&root)).unwrap_err();
    assert!(error.contains("source = original"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_manifest_that_does_not_parse_names_the_pack() {
    let root = scratch("broken");
    write_pack(&root.join("content/open"), "open", "pack_format = 9\n");
    let error = pick(&named("open"), &env(&root)).unwrap_err();
    assert!(error.contains("open") && error.contains("pack.txt"), "{error}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn precedence_is_flag_then_data_dir_then_pack_variable_then_settings_then_default() {
    let root = scratch("precedence");
    for name in ["flag", "variable", "settings"] {
        write_pack(&root.join("content").join(name), name, OWN);
    }
    write_pack(&root.join("content/own"), "own", OWN);
    let mut environment = env(&root);
    environment.data_dir = Some("C:/explicit".into());
    environment.pack = Some("variable".into());
    let mut request = Request { pack: Some("flag".into()), settings_pack: Some("settings".into()), ..Default::default() };

    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (root.join("content/flag"), Origin::PackFlag("flag".into())), "--pack beats the environment");

    request.pack = None;
    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (PathBuf::from("C:/explicit"), Origin::DataDirEnv), "AOWW_DATA_DIR beats AOWW_PACK");

    environment.data_dir = None;
    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (root.join("content/variable"), Origin::PackEnv("variable".into())));

    environment.pack = None;
    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (root.join("content/settings"), Origin::Settings("settings".into())));

    request.settings_pack = None;
    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (root.join("content/own"), Origin::DefaultPack));

    // No directory above `/` can hold a pack, so the chain ends at the development install.
    let bare = Environment { exe: Some(PathBuf::from("/")), ..Default::default() };
    let selected = pick(&request, &bare);
    if aoww_mount::ORIGINAL_DATA_ENABLED {
        let got = selected.unwrap();
        assert_eq!((got.dir, got.origin), (fallback(), Origin::OriginalFallback));
    } else {
        assert!(selected.is_err());
    }

    request.game = Some("C:/game".into());
    environment.data_dir = Some("C:/ignored".into());
    let got = pick(&request, &environment).unwrap();
    assert_eq!((got.dir, got.origin), (PathBuf::from("C:/game"), Origin::GameFlag), "--game beats everything");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn game_and_pack_together_are_an_error() {
    let request = Request { game: Some("C:/game".into()), pack: Some("open".into()), ..Default::default() };
    assert!(pick(&request, &Environment::default()).unwrap_err().contains("--game and --pack"));
}

#[test]
fn empty_environment_values_are_errors_not_silently_ignored() {
    let environment = Environment { data_dir: Some("".into()), ..Default::default() };
    assert!(pick(&Request::default(), &environment).unwrap_err().contains("AOWW_DATA_DIR"));
    let environment = Environment { pack: Some("".into()), ..Default::default() };
    assert!(pick(&Request::default(), &environment).unwrap_err().contains("AOWW_PACK"));
}

#[test]
fn pack_names_are_one_safe_path_component() {
    let (longest, too_long) = ("x".repeat(64), "x".repeat(65));
    for good in ["open_map_1936", "own", "a", "Pack-2.1", longest.as_str()] {
        assert!(validate_name(good).is_ok(), "{good}");
    }
    for bad in [
        "",
        "..",
        ".hidden",
        "trailing.",
        "a/b",
        "a\\b",
        "c:x",
        "con",
        "CON.txt",
        "lpt1",
        "name with space",
        "caf\u{e9}",
        too_long.as_str(),
    ] {
        assert!(validate_name(bad).is_err(), "{bad:?} must be rejected");
    }
}

#[test]
fn the_selection_line_shows_the_absolute_directory_the_rule_and_the_manifest() {
    let root = scratch("line");
    write_pack(&root.join("content/open"), "open", OWN);
    write_pack(&root.join("local/AgeOfWorldWars/packs/open"), "open", OWN);
    let line = pick(&named("open"), &env(&root)).unwrap().line();
    assert!(line.starts_with("data pack: "), "{line}");
    assert!(line.contains("--pack open") && line.contains("manifest name=open source=own") && line.contains("also found"), "{line}");
    assert!(!line.contains(r"\\?\"), "the verbatim prefix is not shown: {line}");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn listing_reports_every_visible_pack_and_marks_shadowed_ones() {
    let root = scratch("list");
    write_pack(&root.join("bin/content/open"), "open", OWN);
    write_pack(&root.join("content/open"), "open", OWN);
    write_pack(&root.join("content/own"), "own", OWN);
    std::fs::create_dir_all(root.join("content/not-a-pack")).unwrap();
    write_pack(&root.join("local/AgeOfWorldWars/packs/extra"), "extra", ORIGINAL);
    // The scratch directory may sit inside a checkout that has its own content/ above it.
    let listing: Vec<_> = list_packs(&env(&root)).into_iter().filter(|l| l.dir.starts_with(&root)).collect();
    let names: Vec<(&str, bool)> = listing.iter().map(|l| (l.name.as_str(), l.shadowed)).collect();
    assert_eq!(names, vec![("open", false), ("open", true), ("own", false), ("extra", false)]);
    assert!(listing[3].manifest.as_ref().is_ok_and(|m| m.source == aoww_data::pack::Source::Original));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn device_names_are_reserved_only_for_the_exact_stem() {
    assert!(validate_name("cOm1.pack.v2").is_err());
    assert!(validate_name("com10.pack.v2").is_ok());
}

#[test]
fn listing_skips_unusable_siblings_and_matches_explicit_lookup() {
    let root = scratch("siblings");
    let content = root.join("content");
    write_pack(&content.join("valid"), "valid", OWN);
    std::fs::create_dir_all(content.join("invalid/pack.txt")).unwrap();
    std::fs::write(content.join("not_a_dir"), "").unwrap();
    let environment = env(&root);
    let rows = list_packs(&environment);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].dir, pick(&named("valid"), &environment).unwrap().dir);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(content.join("valid"), content.join("linked")).unwrap();
        std::os::unix::fs::symlink(content.join("missing"), content.join("broken")).unwrap();
        let rows = list_packs(&environment);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].dir, pick(&named("linked"), &environment).unwrap().dir);
    }
    std::fs::remove_dir_all(root).unwrap();
}
