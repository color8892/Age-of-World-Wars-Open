use super::{PathBuf, mount_own};

const MANIFEST: &str = "name = t\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = own\n";

/// A small own pack in a scratch directory: a manifest, one rule file and one sound.
fn scratch_pack(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("aoww-own-pack-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("common")).unwrap();
    std::fs::create_dir_all(dir.join("sound")).unwrap();
    std::fs::write(dir.join("pack.txt"), MANIFEST).unwrap();
    std::fs::write(dir.join("common/rules.txt"), "rule = 1\n").unwrap();
    std::fs::write(dir.join("sound/a.ogg"), b"a").unwrap();
    dir
}

#[test]
fn own_pack_mounts_in_place_with_a_content_fingerprint() {
    let dir = scratch_pack("mount");
    let mounted = mount_own(&dir).unwrap().expect("declared own pack");
    assert_eq!(mounted.root, mounted.source_root);
    assert!(mounted.enabled.is_empty());
    mounted.fingerprint.validate().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn directory_without_own_manifest_falls_through_to_the_original_data_mount() {
    let dir = std::env::temp_dir().join(format!("aoww-own-pack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(mount_own(&dir).unwrap().is_none(), "no pack.txt");
    std::fs::write(dir.join("pack.txt"), "name = x\npack_format = 1\nstart_date = 1936.1.1\nlanguages = { english }\nsource = original\n")
        .unwrap();
    assert!(mount_own(&dir).unwrap().is_none(), "source = original");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn map_textures_are_cosmetic_but_the_province_tables_are_rules() {
    let dir = scratch_pack("textures");
    std::fs::create_dir_all(dir.join("map/terrain")).unwrap();
    for file in ["map/heightmap.bmp", "map/terrain/atlas0.dds", "map/unitstacks.txt", "map/definition.csv"] {
        std::fs::write(dir.join(file), b"first").unwrap();
    }
    let first = mount_own(&dir).unwrap().unwrap().fingerprint;
    for file in ["map/heightmap.bmp", "map/terrain/atlas0.dds", "map/unitstacks.txt"] {
        std::fs::write(dir.join(file), b"second").unwrap();
    }
    let textures = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_eq!(textures.simulation_digest, first.simulation_digest, "a texture does not change the rules");
    assert_ne!(textures.cosmetic_digest, first.cosmetic_digest);
    std::fs::write(dir.join("map/definition.csv"), b"second").unwrap();
    let table = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_ne!(table.simulation_digest, textures.simulation_digest, "the province table is a rule file");
    assert!(super::is_presentation("map/terrain/colormap_water_0.dds") && !super::is_presentation("map/rivers.bmp"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fingerprint_is_deterministic_and_separates_rules_from_cosmetics() {
    let dir = scratch_pack("fingerprint");
    let first = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_eq!(first, mount_own(&dir).unwrap().unwrap().fingerprint, "deterministic");
    assert!(super::super::inventory(&dir).unwrap().is_empty());
    assert!(super::super::names(&dir).unwrap().is_empty());
    std::fs::create_dir_all(dir.join("localisation")).unwrap();
    std::fs::write(dir.join("localisation/en.yml"), "translated").unwrap();
    let translated = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_eq!(translated.simulation_digest, first.simulation_digest);
    assert_ne!(translated.cosmetic_digest, first.cosmetic_digest);
    std::fs::write(dir.join("sound/a.ogg"), b"changed").unwrap();
    let cosmetic = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_eq!(cosmetic.simulation_digest, first.simulation_digest, "a sound does not change the rules");
    assert_ne!(cosmetic.cosmetic_digest, first.cosmetic_digest);
    std::fs::write(dir.join("common/rules.txt"), "rule = 2\n").unwrap();
    let rules = mount_own(&dir).unwrap().unwrap().fingerprint;
    assert_ne!(rules.simulation_digest, cosmetic.simulation_digest, "a rule file changes the simulation digest");
    std::fs::remove_dir_all(dir).unwrap();
}
