//! Configuration/save regression witnesses; written for final combined validation.
//! Fingerprints come from the actual mount/hash path over isolated tiny trees.
//! No proprietary data, invented production digests, or global DLC selection changes.
use aoww_core::sim::{WarMode, World};
use aoww_data::fingerprint::DataFingerprint;
use aoww_world::state::data_configuration::DataConfiguration;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture {
    root: PathBuf,
    parent: PathBuf,
}
impl Fixture {
    fn new(name: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::current_dir().unwrap().join("target/validation/v157-tests/tmp");
        std::fs::create_dir_all(&parent).unwrap();
        let parent = parent.canonicalize().unwrap();
        let root = parent.join(format!("configuration-{}-{name}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&root).unwrap();
        Self { root: root.canonicalize().unwrap(), parent }
    }
    fn fingerprint(&self, name: &str, simulation: &[u8], cosmetic: &[u8], pack: Option<&str>) -> DataFingerprint {
        let game = self.root.join(name);
        for (relative, bytes) in [("common/rule.txt", simulation), ("gfx/fixture.dds", cosmetic)] {
            let file = game.join(relative);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
        if let Some(pack) = pack {
            // A built-in DLC name: it adds only a has_dlc qualification, no content of its own.
            std::fs::write(game.join("builtin_dlc.txt"), format!("{pack}\n")).unwrap();
        }
        let fp = aoww_core::data_mount::mount(&game).unwrap().fingerprint.clone();
        fp.validate().unwrap();
        assert_eq!(fp.schema, 1);
        fp
    }
    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Resolved absolute fixture children only; the mount cache and source
        // installation are never part of this cleanup.
        if let Ok(root) = self.root.canonicalize()
            && root != self.parent
            && root.starts_with(&self.parent)
        {
            let _ = std::fs::remove_dir_all(root);
        }
    }
}

fn configured_world(fp: &DataFingerprint) -> World {
    let (mut w, _) = aoww_core::testkit::world(WarMode::None);
    let st = std::sync::Arc::get_mut(&mut w.st).unwrap();
    st.data_fingerprint = fp.clone();
    st.installed_dlcs = fp.enabled_dlcs.iter().cloned().collect();
    w.session.data_configuration = DataConfiguration { fingerprint: fp.clone(), origin_verified: true };
    w
}
#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_v157_roundtrip_preserves_both_provenance_states_and_dynamic_payload() {
    let f = Fixture::new("roundtrip");
    let fp = f.fingerprint("game", b"rule = 1", b"art", None);
    for verified in [false, true] {
        let mut source = configured_world(&fp);
        source.session.data_configuration.origin_verified = verified;
        source.day = 79;
        source.pools.manpower[0] = 54321;
        let expected = aoww_core::testkit::world_bytes(&source);
        let path = f.file(if verified { "verified.aoww" } else { "unverified.aoww" });
        aoww_core::sim::save_state::save_to(&source, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[5..9], &aoww_core::save::version().to_le_bytes(), "the current writer carries the manifest");
        let mut loaded = configured_world(&fp);
        loaded.day = 1;
        loaded.pools.manpower[0] = 7;
        aoww_core::sim::save_state::load_from(&mut loaded, &path).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&loaded), expected);
        assert_eq!(loaded.session.data_configuration.origin_verified, verified);
        assert_eq!(aoww_core::sim::world_day::checksum(&loaded), aoww_core::sim::world_day::checksum(&source));
        assert_eq!(aoww_core::sim::data_configuration::data_configuration_warnings(&loaded).is_empty(), verified);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_simulation_content_mismatch_rejects_public_load_atomically() {
    let f = Fixture::new("simulation-mismatch");
    let old = f.fingerprint("old", b"rule = 1", b"art", None);
    let new = f.fingerprint("new", b"rule = 2", b"art", None);
    assert_ne!(old.simulation_digest, new.simulation_digest);
    let mut saved = configured_world(&old);
    saved.day = 111;
    let path = f.file("saved.aoww");
    aoww_core::sim::save_state::save_to(&saved, &path).unwrap();
    let mut target = configured_world(&new);
    target.day = 17;
    target.pools.manpower[0] = 9876;
    let before = aoww_core::testkit::world_bytes(&target);
    let checksum = aoww_core::sim::world_day::checksum(&target);
    assert!(aoww_core::sim::save_state::load_from(&mut target, &path).unwrap_err().to_string().contains("不相容"));
    assert_eq!(aoww_core::testkit::world_bytes(&target), before);
    assert_eq!(aoww_core::sim::world_day::checksum(&target), checksum);
    let mut untouched = configured_world(&new);
    untouched.day = 17;
    untouched.pools.manpower[0] = 9876;
    aoww_core::sim::world_day::step_day(&mut target);
    aoww_core::sim::world_day::step_day(&mut untouched);
    assert_eq!(
        aoww_core::testkit::world_bytes(&target),
        aoww_core::testkit::world_bytes(&untouched),
        "a rejected simulation-content load cannot affect continuation"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_cosmetic_only_dlc_qualification_change_still_rejects_load() {
    let f = Fixture::new("qualification");
    let old = f.fingerprint("with-pack", b"rule = 1", b"art", Some("Fixture Cosmetic Qualification"));
    let new = f.fingerprint("without-pack", b"rule = 1", b"art", None);
    assert_eq!(old.simulation_digest, new.simulation_digest);
    assert_ne!(old.configuration_digest, new.configuration_digest);
    assert!(old.packs.iter().all(|p| !p.affects_checksum && !p.affects_compatibility));
    let saved = configured_world(&old);
    let path = f.file("saved.aoww");
    aoww_core::sim::save_state::save_to(&saved, &path).unwrap();
    let mut target = configured_world(&new);
    aoww_core::testkit::assert_world_unchanged!(
        target,
        assert!(aoww_core::sim::save_state::load_from(&mut target, &path).unwrap_err().to_string().contains("DLC"))
    );
    let mut untouched = configured_world(&new);
    aoww_core::sim::world_day::step_day(&mut target);
    aoww_core::sim::world_day::step_day(&mut untouched);
    assert_eq!(
        aoww_core::testkit::world_bytes(&target),
        aoww_core::testkit::world_bytes(&untouched),
        "a rejected DLC-qualification load cannot affect continuation"
    );
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_cosmetic_content_change_loads_with_warning_and_unchanged_checksum() {
    let f = Fixture::new("cosmetic");
    let old = f.fingerprint("old", b"rule = 1", b"old art", None);
    let new = f.fingerprint("new", b"rule = 1", b"new art", None);
    assert_eq!(old.simulation_digest, new.simulation_digest);
    assert_eq!(old.configuration_digest, new.configuration_digest);
    assert_ne!(old.cosmetic_digest, new.cosmetic_digest);
    let saved = configured_world(&old);
    let mut target = configured_world(&new);
    assert_eq!(
        aoww_core::sim::world_day::checksum(&saved),
        aoww_core::sim::world_day::checksum(&target),
        "cosmetics cannot perturb the simulation checksum"
    );
    let path = f.file("saved.aoww");
    aoww_core::sim::save_state::save_to(&saved, &path).unwrap();
    aoww_core::sim::save_state::load_from(&mut target, &path).unwrap();
    assert_eq!(target.session.data_configuration.fingerprint, old, "retain the saved configuration identity");
    assert_eq!(target.st.data_fingerprint, new, "retain current static data identity");
    assert_eq!(aoww_core::sim::world_day::checksum(&target), aoww_core::sim::world_day::checksum(&saved));
    let warnings = aoww_core::sim::data_configuration::data_configuration_warnings(&target);
    assert!(warnings.iter().any(|s| s.contains("素材")));
    assert!(!warnings.iter().any(|s| s.contains("尚未验证")));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_cosmetic_only_change_continues_one_day_byte_identically() {
    let f = Fixture::new("cosmetic-continuation");
    let old = f.fingerprint("old", b"rule = 1", b"old art", None);
    let new = f.fingerprint("new", b"rule = 1", b"new art", None);
    let mut saved = configured_world(&old);
    saved.day = 37;
    saved.pools.manpower[0] = 54321;
    let path = f.file("saved.aoww");
    aoww_core::sim::save_state::save_to(&saved, &path).unwrap();
    let mut same = configured_world(&old);
    aoww_core::sim::save_state::load_from(&mut same, &path).unwrap();
    let mut changed = configured_world(&new);
    aoww_core::sim::save_state::load_from(&mut changed, &path).unwrap();
    assert_eq!(aoww_core::testkit::world_bytes(&same), aoww_core::testkit::world_bytes(&changed));
    aoww_core::sim::world_day::step_day(&mut same);
    aoww_core::sim::world_day::step_day(&mut changed);
    assert_eq!(aoww_core::sim::world_day::checksum(&same), aoww_core::sim::world_day::checksum(&changed));
    assert_eq!(
        aoww_core::testkit::world_bytes(&same),
        aoww_core::testkit::world_bytes(&changed),
        "a cosmetic change cannot alter next-day simulation state"
    );
    assert!(aoww_core::sim::data_configuration::data_configuration_warnings(&changed).iter().any(|s| s.contains("素材")));
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_invalid_provenance_byte_cannot_promote_an_unverified_origin() {
    let f = Fixture::new("invalid-provenance");
    let fp = f.fingerprint("game", b"rule = 1", b"art", None);
    let mut source = configured_world(&fp);
    source.session.data_configuration.origin_verified = false;
    let path = f.file("saved.aoww");
    aoww_core::sim::save_state::save_to(&source, &path).unwrap();
    let clean = aoww_save_io::strip_trailer(std::fs::read(&path).unwrap()).unwrap();
    // The 29-byte header, then the four-byte marker of the data section.
    let manifest_len = u32::from_le_bytes(clean[33..37].try_into().unwrap()) as usize;
    let flag = 37 + manifest_len;
    assert_eq!(clean[flag], 0);
    let mut target = source.clone();
    let before = aoww_core::testkit::world_bytes(&target);
    for invalid in [2u8, 255] {
        let mut bytes = clean.clone();
        bytes[flag] = invalid;
        std::fs::write(&path, aoww_save_io::with_trailer(bytes)).unwrap();
        assert!(aoww_core::sim::save_state::load_from(&mut target, &path).unwrap_err().to_string().contains("provenance flag"));
        assert!(!target.session.data_configuration.origin_verified);
        assert_eq!(aoww_core::testkit::world_bytes(&target), before);
    }
}

#[test]
#[cfg_attr(not(feature = "real-data-tests"), ignore = "requires proprietary game data; run with --features real-data-tests")]
fn data_configuration_failed_save_keeps_existing_file_and_world_metadata() {
    let f = Fixture::new("failed-save");
    let old = f.fingerprint("old", b"rule = 1", b"art", None);
    let current = f.fingerprint("current", b"rule = 2", b"art", None);
    let mut w = configured_world(&current);
    w.session.data_configuration.fingerprint = old;
    let path = f.file("existing.aoww");
    std::fs::write(&path, b"previous complete file").unwrap();
    let before = w.session.data_configuration.clone();
    let checksum = aoww_core::sim::world_day::checksum(&w);
    let day = w.day;
    assert!(aoww_core::sim::save_state::save_to(&w, &path).unwrap_err().to_string().contains("不相容"));
    assert_eq!(std::fs::read(&path).unwrap(), b"previous complete file");
    assert_eq!(w.session.data_configuration, before);
    assert_eq!(w.day, day);
    assert_eq!(aoww_core::sim::world_day::checksum(&w), checksum);
}
