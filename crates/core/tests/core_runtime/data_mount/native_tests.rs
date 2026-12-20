//! Full installed-source mounting and native World/save witnesses; never modify game-data.
use aoww_core::data_mount::{MountedData, PreparedSources, fingerprint::PortableSha256 as Sha256};
use aoww_core::sim::{WarMode, World};
use std::path::PathBuf;
use std::sync::Arc;

// Keep expensive native witnesses serial even when the caller selects several filters.
static NATIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct NativeFixture {
    root: PathBuf,
    batch: PathBuf,
}
impl NativeFixture {
    fn new(label: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let batch = std::env::current_dir().unwrap().join("target/validation/c12-native/tmp");
        std::fs::create_dir_all(&batch).unwrap();
        let batch = batch.canonicalize().unwrap();
        let root = batch.join(format!("native-{}-{}-{label}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir(&root).unwrap();
        Self { root: root.canonicalize().unwrap(), batch }
    }
    fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }
}
impl Drop for NativeFixture {
    fn drop(&mut self) {
        if let Ok(resolved) = self.root.canonicalize()
            && resolved.starts_with(&self.batch)
            && resolved != self.batch
        {
            let _ = std::fs::remove_dir_all(resolved);
        }
    }
}

fn installed() -> PathBuf {
    let source = aoww_core::testkit::game_dir().expect("C12 requires the installed native data").canonicalize().unwrap();
    // Match the launcher's explicit external install, retaining the revision pin below.
    let expected = std::env::var_os("AOWW_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        if workspace.join("game-data").is_dir() { workspace.join("game-data") } else { workspace.parent().unwrap().join("aoww/game-data") }
    });
    let expected = expected.canonicalize().unwrap();
    assert_eq!(source, expected, "prove this test consumes the selected read-only installation");
    assert_eq!(
        std::fs::read_to_string(source.join("hoi4_rev.txt")).unwrap().trim(),
        "c01a3d507f10bd8c713e88234de69ca110618138",
        "installed 1.19.3 revision pin; audit before changing this expectation"
    );
    source
}

/// The complete installed tree, mounted into this fixture's own cache.
fn native_mount(f: &NativeFixture) -> MountedData {
    let mounted = PreparedSources::prepare(&installed()).unwrap().mount(&f.cache()).unwrap();
    assert!(!mounted.root.starts_with(&mounted.source_root));
    assert!(!mounted.enabled.is_empty(), "the merged data names its built-in DLCs");
    mounted
}

/// The same files under a fingerprint whose simulation (or cosmetic) digest differs, as after an
/// edit of that part of the data. The loaders read identical bytes; only the identity changes.
fn edited(mounted: &MountedData, simulation: bool) -> MountedData {
    let mut data = mounted.clone();
    let digest = if simulation { &mut data.fingerprint.simulation_digest } else { &mut data.fingerprint.cosmetic_digest };
    let mut changed = Sha256::new();
    changed.field(b"aoww-c12-witness-edit");
    changed.field(digest.as_bytes());
    *digest = changed.hex();
    data.fingerprint.validate().unwrap();
    data
}

fn native_world(mounted: &MountedData, map: Arc<aoww_core::map::MapData>) -> World {
    let data = aoww_core::game_data::load_mounted(mounted).expect("native mounted GameData must load");
    assert_eq!(data.installed_dlcs, mounted.enabled);
    assert_eq!(data.data_fingerprint, mounted.fingerprint);
    assert!(!data.countries.is_empty() && !data.states.is_empty() && !data.tech.techs.is_empty());
    // Native 1936 GER history has explicit DLC branches. Verify the loaded OOB
    // references consume this configuration before constructing the actual forces.
    let ger = data.tag_index["GER"];
    let history = &data.history[ger as usize];
    assert_eq!(history.oob.as_deref(), Some(if mounted.enabled.contains("No Step Back") { "GER_1936_nsb" } else { "GER_1936" }));
    assert_eq!(
        history.air_oob.as_deref(),
        Some(if mounted.enabled.contains("By Blood Alone") { "GER_1936_air_bba" } else { "GER_1936_air_legacy" })
    );
    assert_eq!(
        history.naval_oob.as_deref(),
        Some(if mounted.enabled.contains("Man the Guns") { "GER_1936_naval_mtg" } else { "GER_1936_naval" })
    );
    let w = aoww_core::sim::new_world(map, &data, WarMode::None, 1.0);
    assert_eq!(w.st.installed_dlcs, mounted.enabled);
    assert_eq!(w.st.data_fingerprint, mounted.fingerprint);
    assert_eq!(w.session.data_configuration.fingerprint, mounted.fingerprint);
    assert!(w.session.data_configuration.origin_verified);
    for pack in &mounted.fingerprint.packs {
        let source = format!("has_dlc = \"{}\"", pack.name);
        let (block, warnings) = aoww_core::pdx::parse(&source);
        assert!(warnings.is_empty());
        assert_eq!(
            aoww_core::script::conditions::trigger(&w, &aoww_core::pdx::Script::from_block(&block, &Default::default()), ger),
            Some(pack.enabled),
            "{} native has_dlc",
            pack.name
        );
    }
    w
}

fn advance(w: &mut World, threads: usize) {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    pool.install(|| {
        assert_eq!(rayon::current_num_threads(), threads);
        aoww_core::sim::world_day::step_day(w);
    });
}

#[test]
#[cfg_attr(
    not(all(feature = "real-data-tests", feature = "slow-tests")),
    ignore = "complete native worlds and actual 1/8 thread continuation"
)]
fn data_configuration_native_cosmetic_change_continues_real_world_one_and_eight_threads() {
    let _serial = NATIVE.lock().unwrap();
    let f = NativeFixture::new("native-cosmetic");
    let old = native_mount(&f);
    let new = edited(&old, false);
    let map = Arc::new(aoww_core::map::load_mounted(&old).unwrap());
    assert!(matches!(new.fingerprint.compare(&old.fingerprint).unwrap(), aoww_core::data_mount::Compatibility::CosmeticOnly { .. }));
    let file = f.root.join("saved.aoww");
    let expected = {
        let mut original = native_world(&old, map.clone());
        advance(&mut original, 1);
        aoww_core::sim::save_state::save_to(&original, &file).unwrap();
        advance(&mut original, 1);
        (aoww_core::sim::world_day::checksum(&original), aoww_core::testkit::world_bytes(&original))
    };
    for threads in [1, 8] {
        let mut changed = native_world(&new, map.clone());
        aoww_core::sim::save_state::load_from(&mut changed, &file).unwrap();
        assert_eq!(changed.session.data_configuration.fingerprint, old.fingerprint);
        assert_eq!(changed.st.data_fingerprint, new.fingerprint);
        assert!(aoww_core::sim::data_configuration::data_configuration_warnings(&changed).iter().any(|w| w.contains("素材")));
        advance(&mut changed, threads);
        assert_eq!((aoww_core::sim::world_day::checksum(&changed), aoww_core::testkit::world_bytes(&changed)), expected);
        let resumed = f.root.join(format!("resumed-{threads}.aoww"));
        aoww_core::sim::save_state::save_to(&changed, &resumed).unwrap();
        let mut restored = native_world(&new, map.clone());
        aoww_core::sim::save_state::load_from(&mut restored, &resumed).unwrap();
        assert_eq!(aoww_core::testkit::world_bytes(&restored), expected.1);
        advance(&mut changed, 1);
        advance(&mut restored, 8);
        assert_eq!(aoww_core::sim::world_day::checksum(&changed), aoww_core::sim::world_day::checksum(&restored));
        assert_eq!(aoww_core::testkit::world_bytes(&changed), aoww_core::testkit::world_bytes(&restored));
    }
}

fn rejected_continuation(f: &NativeFixture, old: &MountedData, new: &MountedData, map: Arc<aoww_core::map::MapData>, reason: &str) {
    let file = f.root.join("saved.aoww");
    {
        let mut original = native_world(old, map.clone());
        advance(&mut original, 1);
        aoww_core::sim::save_state::save_to(&original, &file).unwrap();
    }
    let expected = {
        let mut untouched = native_world(new, map.clone());
        advance(&mut untouched, 1);
        (aoww_core::sim::world_day::checksum(&untouched), aoww_core::testkit::world_bytes(&untouched))
    };
    for threads in [1, 8] {
        let mut target = native_world(new, map.clone());
        let before = aoww_core::testkit::world_bytes(&target);
        let checksum = aoww_core::sim::world_day::checksum(&target);
        assert!(aoww_core::sim::save_state::load_from(&mut target, &file).unwrap_err().to_string().contains(reason));
        assert_eq!(aoww_core::testkit::world_bytes(&target), before);
        assert_eq!(aoww_core::sim::world_day::checksum(&target), checksum);
        advance(&mut target, threads);
        assert_eq!((aoww_core::sim::world_day::checksum(&target), aoww_core::testkit::world_bytes(&target)), expected);
        let continued = f.root.join(format!("continued-{threads}.aoww"));
        aoww_core::sim::save_state::save_to(&target, &continued).unwrap();
        let mut restored = native_world(new, map.clone());
        aoww_core::sim::save_state::load_from(&mut restored, &continued).unwrap();
        advance(&mut target, 1);
        advance(&mut restored, 8);
        assert_eq!(aoww_core::sim::world_day::checksum(&target), aoww_core::sim::world_day::checksum(&restored));
        assert_eq!(aoww_core::testkit::world_bytes(&target), aoww_core::testkit::world_bytes(&restored));
    }
}

#[test]
#[cfg_attr(
    not(all(feature = "real-data-tests", feature = "slow-tests")),
    ignore = "native simulation change rejection and actual 1/8 thread continuation"
)]
fn data_configuration_native_simulation_change_rejects_atomically_and_continues() {
    let _serial = NATIVE.lock().unwrap();
    let f = NativeFixture::new("native-simulation");
    let old = native_mount(&f);
    let new = edited(&old, true);
    let map = Arc::new(aoww_core::map::load_mounted(&old).unwrap());
    rejected_continuation(&f, &old, &new, map, "模拟资料");
}

#[test]
#[cfg_attr(
    not(all(feature = "real-data-tests", feature = "slow-tests")),
    ignore = "native qualification rejection and actual 1/8 thread continuation"
)]
fn data_configuration_native_qualification_change_rejects_atomically_and_continues() {
    let _serial = NATIVE.lock().unwrap();
    let f = NativeFixture::new("native-qualification");
    let old = native_mount(&f);
    let new = old.without_qualification("Historical German Portraits").unwrap();
    assert_eq!(old.fingerprint.simulation_digest, new.fingerprint.simulation_digest);
    assert_ne!(old.fingerprint.configuration_digest, new.fingerprint.configuration_digest);
    let map = Arc::new(aoww_core::map::load_mounted(&new).unwrap());
    rejected_continuation(&f, &old, &new, map, "DLC 啟用資格");
}
