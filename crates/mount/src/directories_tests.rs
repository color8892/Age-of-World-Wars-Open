use super::resolve_pack_dir;
use std::path::{Path, PathBuf};

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aoww-pack-dir-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn environment_variable_wins_over_any_pack_beside_the_executable() {
    let root = scratch("env");
    std::fs::create_dir_all(root.join("content/own")).unwrap();
    std::fs::write(root.join("content/own/pack.txt"), "").unwrap();
    let exe = root.join("bin/aoww");
    assert_eq!(resolve_pack_dir(Some("/elsewhere".into()), Some(&exe)), Some(PathBuf::from("/elsewhere")));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn own_pack_is_found_in_the_executable_directory_or_a_parent() {
    let root = scratch("ancestor");
    std::fs::create_dir_all(root.join("content/own")).unwrap();
    std::fs::write(root.join("content/own/pack.txt"), "").unwrap();
    for exe in [root.join("aoww"), root.join("target/release/aoww")] {
        assert_eq!(resolve_pack_dir(None, Some(&exe)), Some(root.join("content/own")));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn directory_without_a_manifest_is_not_a_pack_and_falls_through() {
    let root = scratch("nomanifest");
    std::fs::create_dir_all(root.join("content/own")).unwrap();
    // A parent of the scratch directory may legitimately hold a pack (this repository's own), so only
    // the manifest-less sibling must not be chosen.
    assert_ne!(resolve_pack_dir(None, Some(&root.join("aoww"))), Some(root.join("content/own")));
    assert_eq!(resolve_pack_dir(None, None), None);
    assert_eq!(resolve_pack_dir(None, Some(Path::new("/"))), None);
    std::fs::remove_dir_all(root).unwrap();
}
