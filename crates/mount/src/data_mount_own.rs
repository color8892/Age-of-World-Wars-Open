//! Direct mount of a `source = own` content pack.
//!
//! An own pack has no DLC and no original install to copy from, so it is used
//! in place: no cache copy, no DLC names, and a fingerprint that identifies
//! the pack's content (so a save refuses a pack whose rules changed).
use super::{DataFingerprint, MountedData, fingerprint::Sha256};
use aoww_data::pack::{Source, load_manifest};
use std::path::{Path, PathBuf};

/// Top-level directories whose content changes simulation results.
const SIMULATION_DIRS: [&str; 4] = ["common", "history", "map", "events"];

/// Files under `map/` that only the renderer reads: the terrain and height textures and the placement
/// tables for city and unit models. No simulation code opens them (the rules read `provinces.bmp`,
/// `rivers.bmp` and the tables), so editing one must not make an existing save incompatible.
fn is_presentation(name: &str) -> bool {
    const FILES: [&str; 7] = [
        "map/heightmap.bmp",
        "map/terrain.bmp",
        "map/world_normal.bmp",
        "map/trees.bmp",
        "map/cities.bmp",
        "map/cities.txt",
        "map/unitstacks.txt",
    ];
    FILES.contains(&name) || name.starts_with("map/terrain/")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("content pack directory {}: {e}", dir.display()))?;
    let mut paths: Vec<PathBuf> =
        entries.map(|entry| entry.map(|e| e.path())).collect::<Result<_, _>>().map_err(|e| format!("{}: {e}", dir.display()))?;
    paths.sort();
    for path in paths {
        let metadata = std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("{}: symbolic links are not allowed in a content pack", path.display()));
        }
        if metadata.is_dir() {
            collect(&path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

pub(super) fn declared_own(game: &Path) -> Result<bool, String> {
    let manifest = game.join("pack.txt");
    if !manifest.try_exists().map_err(|e| format!("{}: {e}", manifest.display()))? {
        return Ok(false);
    }
    if load_manifest(game)?.source != Source::Own {
        return Ok(false);
    }
    Ok(true)
}

pub(super) fn mount_own(game: &Path) -> Result<Option<MountedData>, String> {
    if !declared_own(game)? {
        return Ok(None);
    }
    let root = game.canonicalize().map_err(|e| format!("content pack {}: {e}", game.display()))?;
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    let mut simulation = Sha256::new();
    let mut cosmetic = Sha256::new();
    simulation.field(b"aoww-own-pack-simulation-v1");
    cosmetic.field(b"aoww-own-pack-cosmetic-v1");
    for file in &files {
        let relative = file.strip_prefix(&root).map_err(|e| e.to_string())?;
        let name = relative.to_string_lossy().replace('\\', "/");
        let classification = name.to_ascii_lowercase();
        let top = classification.split('/').next().unwrap_or_default();
        let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let rules = classification == "pack.txt" || (SIMULATION_DIRS.contains(&top) && !is_presentation(&classification));
        let hash = if rules { &mut simulation } else { &mut cosmetic };
        hash.field(name.as_bytes());
        hash.field(&bytes);
    }
    let mut configuration = Sha256::new();
    configuration.field(b"aoww-dlc-configuration-v1");
    let fingerprint = DataFingerprint {
        schema: 1,
        simulation_digest: simulation.hex(),
        cosmetic_digest: cosmetic.hex(),
        configuration_digest: configuration.hex(),
        enabled_dlcs: Vec::new(),
        packs: Vec::new(),
    };
    fingerprint.validate()?;
    Ok(Some(MountedData { root: root.clone(), source_root: root, fingerprint, enabled: Default::default() }))
}

#[cfg(test)]
#[path = "data_mount_own_unit_tests.rs"]
mod tests;
